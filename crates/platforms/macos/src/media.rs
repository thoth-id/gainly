//! Pause and resume through Apple Events, one `osascript` child process per app (ADR-0026).
//! Players get `pause` and `play`; browsers get a script that pauses the page's media elements
//! in every tab. Only apps that are already running are asked, because `tell` launches a
//! closed app.

use std::ffi::c_void;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use branding::PAUSED_ATTRIBUTE;
use platform::{MediaOutcome, MediaProblem, MediaReport, NowPlaying, NowPlayingSnapshot, PauseMedia, MediaAction, SoundAttribution};

use crate::apps::running_user_apps;
use crate::now_playing;

const OSASCRIPT: &str = "/usr/bin/osascript";
const TIMEOUT: Duration = Duration::from_secs(3);
/// One page that does not answer (a hung tab) costs this much, not the AppleEvent default of about 2 minutes.
pub(crate) const TAB_TIMEOUT_SECS: u32 = 1;
/// `errAETimeout`: the tab did not answer in time. It is skipped, not reported as an error.
pub(crate) const ERR_APPLE_EVENT_TIMEOUT: i32 = -1712;
/// A browser script visits every tab, so it gets room for a few hung ones on top of the 3 s of a player.
pub(crate) const BROWSER_TIMEOUT: Duration = Duration::from_secs(6);
const POLL: Duration = Duration::from_millis(20);

#[link(name = "CoreServices", kind = "framework")]
unsafe extern "C" {
    fn AECreateDesc(type_code: u32, data: *const c_void, size: isize, result: *mut AEDesc) -> i16;
    fn AEDisposeDesc(desc: *mut AEDesc) -> i16;
    fn AEDeterminePermissionToAutomateTarget(target: *const AEDesc, class: u32, id: u32, ask_user: u8) -> i32;
}

#[repr(C)]
struct AEDesc {
    descriptor_type: u32,
    data_handle: *mut c_void,
}

const TYPE_BUNDLE_ID: u32 = u32::from_be_bytes(*b"bund");
const TYPE_WILDCARD: u32 = u32::from_be_bytes(*b"****");
const ERR_NOT_PERMITTED: i32 = -1743;
const ERR_PROC_NOT_FOUND: i32 = -600;
/// `errAEEventWouldRequireUserConsent`: not asked yet, and we did not want to ask.
const ERR_WOULD_REQUIRE_CONSENT: i32 = -1744;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Gate {
    Proceed,
    Skip,
    /// The user was not asked and has not answered before, and we did not want to ask.
    NotAsked,
    Denied,
}

fn gate(status: i32) -> Gate {
    match status {
        ERR_NOT_PERMITTED => Gate::Denied,
        ERR_PROC_NOT_FOUND => Gate::Skip,
        ERR_WOULD_REQUIRE_CONSENT => Gate::NotAsked,
        _ => Gate::Proceed,
    }
}

/// Asks macOS whether the app may control the app. With `ask`, shows the Automation prompt if the
/// user has not answered yet and blocks until they do, with no timeout: the 3 s limit applies
/// only to the script, because killing osascript under a prompt would cancel it.
pub(crate) fn permission(bundle_id: &str, ask: bool) -> Gate {
    let mut target = AEDesc { descriptor_type: 0, data_handle: std::ptr::null_mut() };
    // SAFETY: the pointer and length describe `bundle_id`'s bytes, and `target` is a valid out slot.
    let created = unsafe { AECreateDesc(TYPE_BUNDLE_ID, bundle_id.as_ptr().cast(), bundle_id.len() as isize, &mut target) };
    if created != 0 {
        return Gate::Proceed;
    }
    // SAFETY: `target` was filled by `AECreateDesc` and is disposed right after.
    let status = unsafe { AEDeterminePermissionToAutomateTarget(&target, TYPE_WILDCARD, TYPE_WILDCARD, u8::from(ask)) };
    // SAFETY: `target` is a descriptor we created and have not disposed.
    unsafe { AEDisposeDesc(&mut target) };
    gate(status)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// `player state`, `pause` and `play`.
    Player,
    /// `do JavaScript <js> in <tab>`.
    Safari,
    /// `execute <tab> javascript <js>`.
    Chromium,
}

pub(crate) const TARGETS: &[(&str, Kind)] = &[
    ("com.spotify.client", Kind::Player),
    ("com.apple.Music", Kind::Player),
    ("com.apple.Safari", Kind::Safari),
    ("com.apple.SafariTechnologyPreview", Kind::Safari),
    ("com.kagi.kagimacOS", Kind::Safari),
    ("com.google.Chrome", Kind::Chromium),
    ("com.google.Chrome.canary", Kind::Chromium),
    ("com.brave.Browser", Kind::Chromium),
    ("com.microsoft.edgemac", Kind::Chromium),
    ("company.thebrowser.Browser", Kind::Chromium),
    ("com.vivaldi.Vivaldi", Kind::Chromium),
];

/// Pauses every playing media element and marks it, so resume only touches what we paused.
/// Returns how many it paused. Single quotes only: the script sits inside an AppleScript string.
fn pause_js() -> String {
    format!(
        "(function(){{var n=0;document.querySelectorAll('video,audio').forEach(function(e){{if(!e.paused){{e.pause();e.setAttribute('{PAUSED_ATTRIBUTE}','1');n++;}}}});return n;}})()"
    )
}

fn resume_js() -> String {
    format!(
        "(function(){{var n=0;document.querySelectorAll('[{PAUSED_ATTRIBUTE}]').forEach(function(e){{e.removeAttribute('{PAUSED_ATTRIBUTE}');var p=e.play();if(p&&p.catch){{p.catch(function(){{}});}}n++;}});return n;}})()"
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Pause,
    Resume,
}

pub struct MacMediaControl;

impl PauseMedia for MacMediaControl {
    fn pause(&self, playing: &[String]) -> Vec<MediaReport> {
        run_all(Action::Pause, |_| true, |bundle_id| may_prompt(bundle_id, playing))
    }

    fn resume(&self, bundle_ids: &[String]) -> Vec<MediaReport> {
        run_all(Action::Resume, |bundle_id| bundle_ids.iter().any(|b| b == bundle_id), |_| false)
    }
}

impl SoundAttribution for MacMediaControl {
    fn sound_unattributed(&self, bundle_id: &str) -> bool {
        AUDIO_NOT_ATTRIBUTED.contains(&bundle_id)
    }
}

impl NowPlaying for MacMediaControl {
    fn snapshot(&self, artwork_dir: &Path) -> NowPlayingSnapshot {
        now_playing::snapshot(artwork_dir)
    }

    fn allow_access(&self, bundle_id: &str) -> Result<(), MediaProblem> {
        now_playing::allow_access(bundle_id)
    }

    fn control(&self, player: &str, action: MediaAction, value: Option<f64>) -> Result<(), MediaProblem> {
        now_playing::control(player, action, value)
    }
}

/// Safari's sound comes from WebKit helpers that live outside Safari.app, so the audio
/// system never attributes it to the browser's bundle ID. Without this, the prompt for Safari
/// would never show.
const AUDIO_NOT_ATTRIBUTED: &[&str] = &["com.apple.Safari", "com.apple.SafariTechnologyPreview"];

/// The Automation prompt may appear only for apps making sound now, so pausing never asks
/// about an app the user is not using.
fn may_prompt(bundle_id: &str, playing: &[String]) -> bool {
    AUDIO_NOT_ATTRIBUTED.contains(&bundle_id) || playing.iter().any(|b| b == bundle_id)
}

fn run_all(action: Action, wanted: impl Fn(&str) -> bool, ask: impl Fn(&str) -> bool + Sync) -> Vec<MediaReport> {
    let running = running_user_apps();
    let targets: Vec<(&str, Kind, String)> = TARGETS
        .iter()
        .filter(|(bundle_id, _)| wanted(bundle_id))
        .filter_map(|(bundle_id, kind)| {
            running.iter().find(|a| a.bundle_id == *bundle_id).map(|a| (*bundle_id, *kind, a.name.clone()))
        })
        .collect();
    thread::scope(|scope| {
        let ask = &ask;
        let handles: Vec<_> = targets
            .iter()
            .map(|(bundle_id, kind, _)| {
                scope.spawn(move || match permission(bundle_id, ask(bundle_id)) {
                    Gate::Skip | Gate::NotAsked => None,
                    Gate::Denied => Some(MediaOutcome::Problem(MediaProblem::NotAllowed)),
                    Gate::Proceed => {
                        let limit = if *kind == Kind::Player { TIMEOUT } else { BROWSER_TIMEOUT };
                        Some(outcome(*kind, action, run_for(&script(*kind, action, bundle_id), limit)))
                    }
                })
            })
            .collect();
        targets
            .iter()
            .zip(handles)
            .filter_map(|((bundle_id, _, name), handle)| {
                let outcome = handle.join().unwrap_or(Some(MediaOutcome::Problem(MediaProblem::Failed)))?;
                Some(MediaReport { bundle_id: bundle_id.to_string(), name: name.clone(), outcome })
            })
            .collect()
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Run {
    Finished { success: bool, stdout: String, stderr: String },
    TimedOut,
    SpawnFailed,
}

pub(crate) fn run(script: &str) -> Run {
    run_for(script, TIMEOUT)
}

pub(crate) fn run_for(script: &str, timeout: Duration) -> Run {
    let spawned = Command::new(OSASCRIPT)
        .arg("-e")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn();
    let Ok(mut child) = spawned else { return Run::SpawnFailed };
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let stdout = stdout.join().unwrap_or_default();
    let stderr = stderr.join().unwrap_or_default();
    match status {
        Some(status) => Run::Finished { success: status.success(), stdout, stderr },
        None => Run::TimedOut,
    }
}

fn outcome(kind: Kind, action: Action, run: Run) -> MediaOutcome {
    match run {
        // Some tabs may have been paused before the kill. Resume sweeps the marks, so counting
        // the browser as paused is safe.
        Run::TimedOut if kind != Kind::Player && action == Action::Pause => MediaOutcome::Done,
        Run::Finished { success: true, stdout, .. } => match (action, parse_count(&stdout)) {
            (_, None) => MediaOutcome::Problem(MediaProblem::Failed),
            (Action::Pause, Some(0)) => MediaOutcome::Nothing,
            (Action::Resume, Some(0)) => MediaOutcome::Nothing,
            (_, Some(_)) => MediaOutcome::Done,
        },
        Run::Finished { stderr, .. } => MediaOutcome::Problem(classify(&stderr)),
        Run::TimedOut | Run::SpawnFailed => MediaOutcome::Problem(MediaProblem::Failed),
    }
}

fn parse_count(stdout: &str) -> Option<u32> {
    stdout.trim().parse().ok()
}

/// Reads osascript's error text. Safari, Orion and Chrome all name the "Allow JavaScript from
/// Apple Events" setting when scripts are off; -1743 is "not authorized to send Apple events".
pub(crate) fn classify(stderr: &str) -> MediaProblem {
    let text = stderr.to_lowercase();
    if text.contains("allow javascript from apple events") || text.contains("javascript through applescript is turned off") {
        MediaProblem::JavascriptOff
    } else if text.contains("(-1743)") || text.contains("not authorized") {
        MediaProblem::NotAllowed
    } else {
        MediaProblem::Failed
    }
}

pub(crate) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The AppleScript for one app. Browsers count the tabs that answered; when none did, the last
/// error is raised again so the caller can tell "scripts are off" from "nothing playing".
fn script(kind: Kind, action: Action, bundle_id: &str) -> String {
    let app = quoted(bundle_id);
    match (kind, action) {
        (Kind::Player, Action::Pause) => format!(
            "tell application id {app}\nif player state is playing then\npause\nreturn 1\nend if\nreturn 0\nend tell"
        ),
        (Kind::Player, Action::Resume) => format!("tell application id {app}\nplay\nreturn 1\nend tell"),
        (Kind::Safari | Kind::Chromium, _) => {
            let js = quoted(&if action == Action::Pause { pause_js() } else { resume_js() });
            let call = match kind {
                Kind::Safari => format!("do JavaScript {js} in t"),
                _ => format!("execute t javascript {js}"),
            };
            format!(
                "tell application id {app}\n\
                 set total to 0\n\
                 set answered to 0\n\
                 set lastMessage to \"\"\n\
                 set lastNumber to 0\n\
                 repeat with w in windows\n\
                 repeat with t in tabs of w\n\
                 try\n\
                 with timeout of {TAB_TIMEOUT_SECS} second\n\
                 set r to {call}\n\
                 end timeout\n\
                 set total to total + (r as integer)\n\
                 set answered to answered + 1\n\
                 on error m number n\n\
                 if n is not {ERR_APPLE_EVENT_TIMEOUT} then\n\
                 set lastMessage to m\n\
                 set lastNumber to n\n\
                 end if\n\
                 end try\n\
                 end repeat\n\
                 end repeat\n\
                 if answered is 0 and lastNumber is not 0 then error lastMessage number lastNumber\n\
                 return total\n\
                 end tell"
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn failed(stderr: &str) -> Run {
        Run::Finished { success: false, stdout: String::new(), stderr: stderr.to_string() }
    }

    fn ok(stdout: &str) -> Run {
        Run::Finished { success: true, stdout: stdout.to_string(), stderr: String::new() }
    }

    #[test]
    fn player_scripts_pause_only_when_playing() {
        let pause = script(Kind::Player, Action::Pause, "com.spotify.client");
        assert!(pause.starts_with("tell application id \"com.spotify.client\""));
        assert!(pause.contains("if player state is playing then\npause"));
        assert_eq!(script(Kind::Player, Action::Resume, "com.apple.Music"), "tell application id \"com.apple.Music\"\nplay\nreturn 1\nend tell");
    }

    #[test]
    fn safari_style_and_chromium_style_use_their_own_verbs() {
        let safari = script(Kind::Safari, Action::Pause, "com.kagi.kagimacOS");
        assert!(safari.contains("do JavaScript \"(function(){var n=0;"));
        assert!(safari.contains("\" in t\n"));
        let chrome = script(Kind::Chromium, Action::Pause, "com.google.Chrome");
        assert!(chrome.contains("execute t javascript \"(function(){var n=0;"));
        assert!(chrome.contains("repeat with t in tabs of w"));
        let resume = script(Kind::Chromium, Action::Resume, "com.google.Chrome");
        assert!(resume.contains(&format!("[{PAUSED_ATTRIBUTE}]")) && !resume.contains("e.pause()"));
    }

    #[test]
    fn a_hung_tab_costs_a_second_and_is_not_an_error() {
        let script = script(Kind::Safari, Action::Pause, "com.kagi.kagimacOS");
        assert!(script.contains("with timeout of 1 second\nset r to do JavaScript"), "{script}");
        assert!(script.contains("if n is not -1712 then\nset lastMessage to m"), "{script}");
        assert!(BROWSER_TIMEOUT > TIMEOUT);
    }

    #[test]
    fn page_scripts_have_no_double_quotes_to_break_the_applescript_string() {
        for js in [pause_js(), resume_js()] {
            assert!(!js.contains('"') && !js.contains('\\'));
        }
        assert_eq!(quoted("a\"b\\c"), "\"a\\\"b\\\\c\"");
    }

    #[test]
    fn counts_become_outcomes() {
        assert_eq!(outcome(Kind::Safari, Action::Pause, ok("3\n")), MediaOutcome::Done);
        assert_eq!(outcome(Kind::Safari, Action::Pause, ok("0\n")), MediaOutcome::Nothing);
        assert_eq!(outcome(Kind::Safari, Action::Resume, ok("2\n")), MediaOutcome::Done);
        assert_eq!(outcome(Kind::Safari, Action::Pause, ok("missing value\n")), MediaOutcome::Problem(MediaProblem::Failed));
    }

    #[test]
    fn errors_are_classified_from_osascript_text() {
        let safari = "execution error: You must enable the 'Allow JavaScript from Apple Events' option in Safari's Develop menu to use 'do JavaScript'. (8)";
        let chrome = "execution error: Google Chrome got an error: Executing JavaScript through AppleScript is turned off. To turn it on, from the menu bar, go to View > Developer > Allow JavaScript from Apple Events. (12)";
        let denied = "execution error: Not authorized to send Apple events to Spotify. (-1743)";
        assert_eq!(outcome(Kind::Safari, Action::Pause, failed(safari)), MediaOutcome::Problem(MediaProblem::JavascriptOff));
        assert_eq!(outcome(Kind::Safari, Action::Pause, failed(chrome)), MediaOutcome::Problem(MediaProblem::JavascriptOff));
        assert_eq!(outcome(Kind::Safari, Action::Pause, failed(denied)), MediaOutcome::Problem(MediaProblem::NotAllowed));
        assert_eq!(outcome(Kind::Safari, Action::Pause, failed("execution error: Connection is invalid. (-609)")), MediaOutcome::Problem(MediaProblem::Failed));
        assert_eq!(outcome(Kind::Player, Action::Pause, Run::TimedOut), MediaOutcome::Problem(MediaProblem::Failed));
        assert_eq!(outcome(Kind::Safari, Action::Resume, Run::TimedOut), MediaOutcome::Problem(MediaProblem::Failed));
        assert_eq!(outcome(Kind::Safari, Action::Pause, Run::SpawnFailed), MediaOutcome::Problem(MediaProblem::Failed));
    }

    #[test]
    fn a_browser_script_that_timed_out_counts_as_paused() {
        assert_eq!(outcome(Kind::Chromium, Action::Pause, Run::TimedOut), MediaOutcome::Done);
        assert_eq!(outcome(Kind::Safari, Action::Pause, Run::TimedOut), MediaOutcome::Done);
    }

    #[test]
    fn prompts_only_for_apps_making_sound_except_safari() {
        let playing = vec!["com.google.Chrome".to_string()];
        assert!(may_prompt("com.google.Chrome", &playing));
        assert!(!may_prompt("com.spotify.client", &playing));
        assert!(may_prompt("com.apple.Safari", &[]));
        assert!(SoundAttribution::sound_unattributed(&MacMediaControl, "com.apple.SafariTechnologyPreview"));
        assert!(!SoundAttribution::sound_unattributed(&MacMediaControl, "com.google.Chrome"));
    }

    #[test]
    fn permission_status_maps_to_a_gate() {
        assert_eq!(gate(0), Gate::Proceed);
        assert_eq!(gate(-1743), Gate::Denied);
        assert_eq!(gate(-600), Gate::Skip);
        assert_eq!(gate(-1744), Gate::NotAsked);
        assert_eq!(gate(-128), Gate::Proceed);
    }

    #[test]
    fn every_target_has_a_unique_bundle_id() {
        let mut ids: Vec<_> = TARGETS.iter().map(|(id, _)| *id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), TARGETS.len());
    }
}
