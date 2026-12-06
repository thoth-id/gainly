//! What music apps and browser tabs are playing, and the controls for them (ADR-0031). Same
//! channel as ADR-0026: one `osascript` child process per app, only for apps that are running
//! and already allowed, never a permission prompt.
//!
//! Player ids: Music and Spotify use their bundle ID. A Chromium tab is `<bundleId>:<windowId>:<tabId>`.
//! Safari, Safari Technology Preview and Orion give tabs no id, so their tab is
//! `<bundleId>:<windowId>:<position>:<host>`: the position in the window can shift when tabs are
//! closed or moved, and the action script refuses to act when the tab at that position no longer
//! has the listed host.
//! An app that cannot be asked is one entry with the bundle ID as its id.

use std::fs;
use std::path::Path;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use std::thread;

use platform::{Artwork, MediaProblem, NowPlayingSnapshot, MediaAction, PlayerCapabilities, PlayerInfo, PlayerKind};
use serde_json::Value;

use crate::apps::running_user_apps;
use crate::media::{ERR_APPLE_EVENT_TIMEOUT, Gate, Kind, Run, TAB_TIMEOUT_SECS, TARGETS, classify, permission, quoted, run, run_for};

/// Separates the fields of a player's answer. Track names do not contain it.
const SEP: &str = "character id 31";
/// Artwork files kept in the folder; older ones are removed when a new one is written.
const KEEP_ARTWORK: usize = 64;
const INCOMING: &str = "incoming.tmp";

/// The script visits every tab, and a hung tab costs a second (`TAB_TIMEOUT_SECS`) the first time:
/// the limit leaves room for several of them on top of the answers of the others.
const TABS_TIMEOUT: Duration = Duration::from_secs(8);
/// Polls in a row whose answer is replaced by the last one known, after a timeout.
const KEEP_POLLS: u8 = 2;

const MUSIC: &str = "com.apple.Music";
const SPOTIFY: &str = "com.spotify.client";

/// Picks the media element the page's controls act on: the first that is playing, else the first
/// that has played. Muted elements without media session data are skipped (background loops).
/// Single quotes only: the script sits inside an AppleScript string.
const PICK_JS: &str = "var e=null,all=document.querySelectorAll('video,audio'),ms=navigator.mediaSession&&navigator.mediaSession.metadata;for(var i=0;i<all.length;i++){var c=all[i];if(!(c.currentTime>0||!c.paused)||(c.muted&&!ms))continue;if(!e||(e.paused&&!c.paused))e=c;}";

/// The sites whose own next and previous buttons the page offers, with the selector of each. The
/// only place to extend. Neither selector may contain quotes or backslashes.
const SITE_BUTTONS: [(&str, &str, &str); 2] = [
    ("www.youtube.com", ".ytp-next-button", ".ytp-prev-button"),
    ("music.youtube.com", "ytmusic-player-bar .next-button", "ytmusic-player-bar .previous-button"),
];

/// Defines `f(0)` and `f(1)`: the next and previous button of the site, only when it is there, visible
/// and not disabled. Also used to click it.
fn buttons_js() -> String {
    let table = SITE_BUTTONS.iter().map(|(host, next, previous)| format!("'{host}':['{next}','{previous}']")).collect::<Vec<_>>().join(",");
    format!(
        "var B={{{table}}},b=B[location.hostname],f=function(k){{var n=b&&document.querySelector(b[k]);return n&&!n.disabled&&n.getAttribute('aria-disabled')!=='true'&&n.getClientRects().length>0?n:null;}};"
    )
}

fn snapshot_js() -> String {
    let buttons = buttons_js();
    format!(
        "(function(){{{buttons}{PICK_JS}if(!e)return '';var a='',w=-1;if(ms&&ms.artwork){{for(var j=0;j<ms.artwork.length;j++){{var g=ms.artwork[j],n=parseInt(String(g.sizes||'').split(' ')[0].split('x')[0],10)||0;if(n>w){{w=n;a=g.src||'';}}}}}}var d=e.duration;return JSON.stringify({{t:document.title,h:location.hostname,mt:ms?ms.title:'',ma:ms?ms.artist:'',mb:ms?ms.album:'',art:a,p:e.paused||e.ended,c:e.currentTime,d:isFinite(d)?d:null,r:e.playbackRate,v:e.volume,m:e.muted,nx:f(0)?1:0,pv:f(1)?1:0,o:Math.round(performance.timeOrigin)}});}})()"
    )
}

/// `host` and `origin` are what the tab had when it was listed (`origin` is when its page loaded, 0
/// for none). A Safari-style tab id is a position, so the page refuses (returns -1) when the tab
/// there now is another page, even on the same host.
fn action_js(action: MediaAction, value: f64, host: &str, origin: i64) -> String {
    let act = match action {
        MediaAction::Play => "var p=e.play();if(p&&p.catch){p.catch(function(){});}".to_string(),
        MediaAction::Pause => "e.pause();".to_string(),
        MediaAction::Seek => format!("e.currentTime={value};"),
        MediaAction::SetVolume => format!("e.volume={};", value.clamp(0.0, 1.0)),
        MediaAction::SetMuted => format!("e.muted={};", value != 0.0),
        MediaAction::Skip => format!("var d=isFinite(e.duration)?e.duration:1e12;e.currentTime=Math.max(0,Math.min(d,e.currentTime+({value})));"),
        MediaAction::SetRate => format!("e.playbackRate={value};"),
        MediaAction::Next | MediaAction::Previous => String::new(),
    };
    let host_check = if host.is_empty() { String::new() } else { format!("if(location.hostname!=='{host}')return -1;") };
    let origin_check = if origin == 0 { String::new() } else { format!("if(Math.round(performance.timeOrigin)!=={origin})return -1;") };
    let check = format!("{host_check}{origin_check}");
    if matches!(action, MediaAction::Next | MediaAction::Previous) {
        let (buttons, index) = (buttons_js(), usize::from(action == MediaAction::Previous));
        return format!("(function(){{{check}{buttons}var n=f({index});if(!n)return 0;n.click();return 1;}})()");
    }
    format!("(function(){{{check}{PICK_JS}if(!e)return 0;{act}return 1;}})()")
}

enum Asked {
    /// `unsettled`: the answer failed and `players` are the last known ones (or none yet).
    Players { players: Vec<PlayerInfo>, unsettled: bool },
    Hint(MediaProblem),
    Nothing,
}

pub fn snapshot(artwork_dir: &Path) -> NowPlayingSnapshot {
    let running = running_user_apps();
    let targets: Vec<(&str, Kind, String)> = TARGETS
        .iter()
        .filter_map(|(bundle_id, kind)| {
            running.iter().find(|a| a.bundle_id == *bundle_id).map(|a| (*bundle_id, *kind, a.name.clone()))
        })
        .collect();
    thread::scope(|scope| {
        let handles: Vec<_> = targets
            .iter()
            .map(|(bundle_id, kind, name)| scope.spawn(move || ask(bundle_id, *kind, name, artwork_dir)))
            .collect();
        let mut snapshot = NowPlayingSnapshot::default();
        for ((bundle_id, kind, name), handle) in targets.iter().zip(handles) {
            match handle.join().unwrap_or(Asked::Nothing) {
                Asked::Players { players, unsettled } => {
                    snapshot.players.extend(players);
                    if unsettled {
                        snapshot.unsettled.push(bundle_id.to_string());
                    }
                }
                Asked::Hint(problem) => snapshot.players.push(hint_entry(bundle_id, *kind, name, problem)),
                Asked::Nothing => {}
            }
        }
        snapshot
    })
}

fn ask(bundle_id: &str, kind: Kind, name: &str, artwork_dir: &Path) -> Asked {
    match permission(bundle_id, false) {
        Gate::Skip => return Asked::Nothing,
        Gate::NotAsked => return Asked::Hint(MediaProblem::NotAsked),
        Gate::Denied => return Asked::Hint(MediaProblem::NotAllowed),
        Gate::Proceed => {}
    }
    let (script, limit) = if kind == Kind::Player {
        (player_script(bundle_id), None)
    } else {
        (tabs_script(kind, bundle_id, &skipped_tabs(&mut STUCK.lock().unwrap_or_else(|p| p.into_inner()), bundle_id, Instant::now())), Some(TABS_TIMEOUT))
    };
    let finished = match limit {
        Some(limit) => run_for(&script, limit),
        None => run(&script),
    };
    match finished {
        Run::Finished { success: true, stdout, .. } => {
            if kind != Kind::Player {
                note_stuck(&mut STUCK.lock().unwrap_or_else(|p| p.into_inner()), bundle_id, &stdout, Instant::now());
            }
            let players = if kind == Kind::Player {
                parse_player(bundle_id, name, &stdout, artwork_dir).into_iter().collect()
            } else {
                parse_tabs(bundle_id, name, &stdout)
            };
            remember(&mut stale(), bundle_id, &players);
            Asked::Players { players, unsettled: false }
        }
        Run::Finished { stderr, .. } => match classify(&stderr) {
            MediaProblem::Failed => unreachable_answer(bundle_id),
            problem => {
                remember(&mut stale(), bundle_id, &[]);
                Asked::Hint(problem)
            }
        },
        Run::TimedOut | Run::SpawnFailed => unreachable_answer(bundle_id),
    }
}

/// The app did not answer this time (slow, busy, an error that is not about permissions): that is
/// not "nothing playing", so its last players stay for a few polls.
fn unreachable_answer(bundle_id: &str) -> Asked {
    let (players, unsettled) = fall_back(&mut stale(), bundle_id);
    Asked::Players { players, unsettled }
}

type Known = HashMap<String, (Vec<PlayerInfo>, u8)>;

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);

fn stale() -> std::sync::MutexGuard<'static, Option<Known>> {
    KNOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn remember(known: &mut Option<Known>, bundle_id: &str, players: &[PlayerInfo]) {
    known.get_or_insert_with(HashMap::new).insert(bundle_id.to_string(), (players.to_vec(), 0));
}

/// A failed answer is not "nothing playing": keep the last players for `KEEP_POLLS` polls in a
/// row, and say the app is unsettled for as long. After that the app has no players.
fn fall_back(known: &mut Option<Known>, bundle_id: &str) -> (Vec<PlayerInfo>, bool) {
    let (players, misses) = known.get_or_insert_with(HashMap::new).entry(bundle_id.to_string()).or_default();
    *misses = misses.saturating_add(1);
    if *misses > KEEP_POLLS {
        players.clear();
    }
    (players.clone(), *misses <= KEEP_POLLS)
}

fn hint_entry(bundle_id: &str, kind: Kind, name: &str, problem: MediaProblem) -> PlayerInfo {
    PlayerInfo {
        id: bundle_id.to_string(),
        kind: player_kind(bundle_id, kind),
        bundle_id: bundle_id.to_string(),
        app_name: name.to_string(),
        title: None,
        artist: None,
        album: None,
        host: None,
        artwork: None,
        playing: false,
        position: 0.0,
        duration: None,
        rate: 1.0,
        volume: None,
        muted: None,
        capabilities: PlayerCapabilities::default(),
        hint: Some(problem),
    }
}

fn player_kind(bundle_id: &str, kind: Kind) -> PlayerKind {
    match (kind, bundle_id) {
        (Kind::Player, SPOTIFY) => PlayerKind::Spotify,
        (Kind::Player, _) => PlayerKind::Music,
        _ => PlayerKind::Browser,
    }
}

/// Reads one field into a variable, leaving it empty when the app has no value (a radio stream
/// has no duration). Numbers go out as whole thousandths so the locale's decimal mark never shows.
fn grab(var: &str, expr: &str) -> String {
    format!("set {var} to \"\"\ntry\nset {var} to ({expr}) as text\nend try\n")
}

fn player_script(bundle_id: &str) -> String {
    let app = quoted(bundle_id);
    let spotify = bundle_id == SPOTIFY;
    let duration = if spotify { "(duration of t) as integer" } else { "((duration of t) * 1000) div 1" };
    let mut script = format!(
        "tell application id {app}\nset s to player state as text\nif s is not \"playing\" and s is not \"paused\" then return \"\"\nset t to current track\n"
    );
    script += &grab("n", "name of t");
    script += &grab("ar", "artist of t");
    script += &grab("al", "album of t");
    script += &grab("d", duration);
    script += &grab("p", "((player position) * 1000) div 1");
    script += &grab("k", if spotify { "id of t" } else { "persistent ID of t" });
    script += &grab("u", if spotify { "artwork url of t" } else { "\"\"" });
    script += &format!("set sep to {SEP}\nreturn s & sep & n & sep & ar & sep & al & sep & d & sep & p & sep & k & sep & u\nend tell");
    script
}

fn text_or_none(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn millis(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0).map(|v| v / 1000.0)
}

fn https(url: &str) -> Option<Artwork> {
    let url = url.trim();
    (url.starts_with("https://") && url.len() < 2048 && !url.contains(char::is_whitespace)).then(|| Artwork::Url(url.to_string()))
}

fn parse_player(bundle_id: &str, name: &str, stdout: &str, artwork_dir: &Path) -> Option<PlayerInfo> {
    let fields: Vec<&str> = stdout.trim_end_matches(['\n', '\r']).split('\u{1f}').collect();
    let [state, title, artist, album, duration, position, track_id, artwork_url] = fields[..] else { return None };
    let spotify = bundle_id == SPOTIFY;
    let duration = if spotify { duration.trim().parse::<f64>().ok().map(|ms| ms / 1000.0) } else { millis(duration) };
    let artwork = if spotify { https(artwork_url) } else { music_artwork(artwork_dir, track_id) };
    Some(PlayerInfo {
        id: bundle_id.to_string(),
        kind: if spotify { PlayerKind::Spotify } else { PlayerKind::Music },
        bundle_id: bundle_id.to_string(),
        app_name: name.to_string(),
        title: text_or_none(title),
        artist: text_or_none(artist),
        album: text_or_none(album),
        host: None,
        artwork,
        playing: state == "playing",
        position: millis(position).unwrap_or(0.0),
        duration: duration.filter(|d| *d > 0.0),
        rate: 1.0,
        volume: None,
        muted: None,
        capabilities: PlayerCapabilities { play: true, pause: true, next: true, previous: true, seek: true, skip: true, ..Default::default() },
        hint: None,
    })
}

static MUSIC_ARTWORK: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

fn music_artwork(dir: &Path, track_id: &str) -> Option<Artwork> {
    if track_id.is_empty() || !track_id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let mut last = MUSIC_ARTWORK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some((key, id)) = last.as_ref() {
        if key == track_id && id.as_ref().is_none_or(|id| artwork_file(dir, id).is_some()) {
            return id.clone().map(Artwork::Cached);
        }
    }
    match fetch_music_artwork(dir, track_id) {
        Fetched::Cover(id) => {
            *last = Some((track_id.to_string(), Some(id.clone())));
            Some(Artwork::Cached(id))
        }
        Fetched::NoCover => {
            *last = Some((track_id.to_string(), None));
            None
        }
        // The track changed since it was listed: the next poll lists the new one.
        Fetched::TrackChanged => None,
    }
}

enum Fetched {
    Cover(String),
    NoCover,
    TrackChanged,
}

/// The script writes the cover only while the current track is still `track_id`, so a cover is
/// never saved under another track's id.
fn artwork_script(track_id: &str, incoming: &Path) -> String {
    format!(
        "tell application id {app}\nif (persistent ID of current track) is not {track} then return \"changed\"\nset d to raw data of artwork 1 of current track\nend tell\n\
         set f to open for access POSIX file {path} with write permission\n\
         set eof f to 0\nwrite d to f\nclose access f\nreturn \"ok\"",
        app = quoted(MUSIC),
        track = quoted(track_id),
        path = quoted(&incoming.to_string_lossy()),
    )
}

fn fetch_music_artwork(dir: &Path, track_id: &str) -> Fetched {
    if fs::create_dir_all(dir).is_err() {
        return Fetched::NoCover;
    }
    let incoming = dir.join(INCOMING);
    let answer = run(&artwork_script(track_id, &incoming));
    if matches!(&answer, Run::Finished { success: true, stdout, .. } if stdout.trim() == "changed") {
        return Fetched::TrackChanged;
    }
    let bytes = if matches!(answer, Run::Finished { success: true, .. }) { fs::read(&incoming).ok() } else { None };
    let _ = fs::remove_file(&incoming);
    let Some(extension) = bytes.as_deref().and_then(image_extension) else { return Fetched::NoCover };
    let bytes = bytes.unwrap_or_default();
    let id = format!("{:016x}", fnv1a(&bytes));
    let target = dir.join(format!("{id}.{extension}"));
    if !target.exists() {
        if fs::write(&target, &bytes).is_err() {
            return Fetched::NoCover;
        }
        prune(dir, KEEP_ARTWORK);
    }
    Fetched::Cover(id)
}

fn artwork_file(dir: &Path, id: &str) -> Option<std::path::PathBuf> {
    ["jpg", "png"].iter().map(|ext| dir.join(format!("{id}.{ext}"))).find(|path| path.exists())
}

fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("jpg")
    } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some("png")
    } else {
        None
    }
}

fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3))
}

fn prune(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut files: Vec<_> = entries
        .filter_map(Result::ok)
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, path) in files.into_iter().skip(keep) {
        let _ = fs::remove_file(path);
    }
}

/// One line per tab with media: `<windowId>:<tab>`, a tab character (character id 9, because `tab` is
/// also a class in some browsers' dictionaries) and the page script's JSON. A tab that does not answer
/// within a second gets the line `<windowId>:<tab>`, the separator and `!timeout`, so the caller can
/// skip it for a while; tabs whose key is in `skip` are not asked. When no tab answered and one failed,
/// its error is raised so the caller can tell "scripts are off" from "nothing playing".
fn tabs_script(kind: Kind, bundle_id: &str, skip: &[String]) -> String {
    let app = quoted(bundle_id);
    let js = quoted(&snapshot_js());
    let (call, key) = match kind {
        Kind::Safari => (format!("do JavaScript {js} in t"), "i"),
        _ => (format!("execute t javascript {js}"), "my idtext(id of t)"),
    };
    let skip = skip.iter().map(|k| quoted(k)).collect::<Vec<_>>().join(", ");
    format!(
        "{ID_TEXT}\
         tell application id {app}\n\
         set out to \"\"\n\
         set answered to 0\n\
         set lastMessage to \"\"\n\
         set lastNumber to 0\n\
         set skipKeys to {{{skip}}}\n\
         repeat with w in windows\n\
         set wid to my idtext(id of w)\n\
         set i to 0\n\
         repeat with t in tabs of w\n\
         set i to i + 1\n\
         set k to \"\"\n\
         try\n\
         set k to wid & \":\" & ({key})\n\
         if k is not in skipKeys then\n\
         with timeout of {TAB_TIMEOUT_SECS} second\n\
         set r to {call}\n\
         end timeout\n\
         set answered to answered + 1\n\
         if r is not missing value and r is not \"\" then set out to out & k & (character id 9) & r & linefeed\n\
         end if\n\
         on error m number n\n\
         if n is {ERR_APPLE_EVENT_TIMEOUT} then\n\
         set out to out & k & (character id 9) & \"{TIMEOUT_MARK}\" & linefeed\n\
         else\n\
         set lastMessage to m\n\
         set lastNumber to n\n\
         end if\n\
         end try\n\
         end repeat\n\
         end repeat\n\
         if answered is 0 and lastNumber is not 0 then error lastMessage number lastNumber\n\
         return out\n\
         end tell"
    )
}

/// Ids above 2^29 are reals to AppleScript, and a real prints as `1,414538231E+9` (in this locale),
/// so the id is written in two integer halves.
const ID_TEXT: &str = "on idtext(n)\nset hi to (n div 1000000) as integer\nset lo to (n mod 1000000) as integer\nif hi is 0 then return lo as text\nreturn (hi as text) & (text 2 thru -1 of ((1000000 + lo) as text))\nend idtext\n";

const TIMEOUT_MARK: &str = "!timeout";
/// How long a tab that did not answer is left alone by the polls. The user's own commands still try it.
const STUCK_FOR: Duration = Duration::from_secs(60);

/// Tabs that did not answer, by bundle ID and key (`<windowId>:<tab>`), and when. A Safari-style key
/// is a position, so after tabs move the wrong tab may be skipped until the minute is over.
type Stuck = HashMap<(String, String), Instant>;

static STUCK: Mutex<Option<Stuck>> = Mutex::new(None);

/// Keys to skip for this app now; forgets the ones whose minute is over.
fn skipped_tabs(stuck: &mut Option<Stuck>, bundle_id: &str, now: Instant) -> Vec<String> {
    let map = stuck.get_or_insert_with(HashMap::new);
    map.retain(|_, since| now.duration_since(*since) < STUCK_FOR);
    let mut keys: Vec<String> = map.keys().filter(|(b, _)| b == bundle_id).map(|(_, k)| k.clone()).collect();
    keys.sort();
    keys
}

/// Notes the tabs of an answer that timed out. A tab already noted keeps its first time.
fn note_stuck(stuck: &mut Option<Stuck>, bundle_id: &str, stdout: &str, now: Instant) {
    let map = stuck.get_or_insert_with(HashMap::new);
    for key in timed_out_keys(stdout) {
        map.entry((bundle_id.to_string(), key)).or_insert(now);
    }
}

fn timed_out_keys(stdout: &str) -> Vec<String> {
    stdout
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, rest)| rest.trim() == TIMEOUT_MARK)
        .map(|(key, _)| key.to_string())
        .collect()
}

fn parse_tabs(bundle_id: &str, name: &str, stdout: &str) -> Vec<PlayerInfo> {
    let positional = TARGETS.iter().any(|(b, k)| *b == bundle_id && *k == Kind::Safari);
    let mut tabs: Vec<(Option<(i64, i64)>, PlayerInfo)> = stdout
        .lines()
        .filter_map(|line| Some((tab_order(line), parse_tab(bundle_id, name, line, positional)?)))
        .collect();
    // The app lists windows front to back, so without this the cards swap as the user switches windows.
    tabs.sort_by_key(|(order, _)| *order);
    tabs.into_iter().map(|(_, tab)| tab).collect()
}

fn tab_order(line: &str) -> Option<(i64, i64)> {
    let (window, tab) = line.split_once('\t')?.0.split_once(':')?;
    Some((window.parse().ok()?, tab.parse().ok()?))
}

fn parse_tab(bundle_id: &str, name: &str, line: &str, positional: bool) -> Option<PlayerInfo> {
    let (key, json) = line.split_once('\t')?;
    let value: Value = serde_json::from_str(json).ok()?;
    let text = |field: &str| value.get(field).and_then(Value::as_str).and_then(text_or_none);
    let number = |field: &str| value.get(field).and_then(Value::as_f64).filter(|v| v.is_finite() && *v >= 0.0);
    let flag = |field: &str| value.get(field).and_then(Value::as_i64) == Some(1);
    let duration = number("d").filter(|d| *d > 0.0);
    Some(PlayerInfo {
        id: if positional {
            let origin = value.get("o").and_then(Value::as_f64).filter(|o| o.is_finite() && *o > 0.0).unwrap_or(0.0) as i64;
            format!("{bundle_id}:{key}:{}:{origin}", safe_host(text("h").as_deref()))
        } else {
            format!("{bundle_id}:{key}")
        },
        kind: PlayerKind::Browser,
        bundle_id: bundle_id.to_string(),
        app_name: name.to_string(),
        title: text("mt").or_else(|| text("t")),
        artist: text("ma"),
        album: text("mb"),
        host: text("h"),
        artwork: text("art").and_then(|url| https(&url)),
        playing: !value.get("p").and_then(Value::as_bool).unwrap_or(true),
        position: number("c").unwrap_or(0.0),
        duration,
        rate: number("r").filter(|r| *r > 0.0).unwrap_or(1.0),
        volume: number("v").map(|v| v.min(1.0)),
        muted: value.get("m").and_then(Value::as_bool),
        capabilities: PlayerCapabilities {
            play: true,
            pause: true,
            next: flag("nx"),
            previous: flag("pv"),
            seek: duration.is_some(),
            volume: true,
            mute: true,
            skip: duration.is_some(),
            rate: true,
        },
        hint: None,
    })
}

/// The host as it may appear in an id and in a script: letters, digits, dots and dashes, else none.
fn safe_host(host: Option<&str>) -> String {
    host.filter(|h| h.len() <= 253 && h.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')).unwrap_or_default().to_string()
}

#[derive(Debug, PartialEq, Eq)]
enum Target<'a> {
    Player(&'a str),
    /// `host` and `origin` are set for the positional ids of Safari-style browsers.
    Tab { bundle_id: &'a str, window: i64, tab: i64, host: Option<&'a str>, origin: i64 },
}

fn parse_id(id: &str) -> Option<Target<'_>> {
    let mut parts = id.splitn(5, ':');
    let bundle_id = parts.next()?;
    let (Some(window), Some(tab)) = (parts.next(), parts.next()) else {
        return (bundle_id == id && TARGETS.iter().any(|(b, k)| *b == id && *k == Kind::Player)).then_some(Target::Player(bundle_id));
    };
    let kind = TARGETS.iter().find(|(b, k)| *b == bundle_id && *k != Kind::Player)?.1;
    let (host, origin) = match (kind, parts.next(), parts.next()) {
        (Kind::Safari, Some(host), Some(origin)) if safe_host(Some(host)) == host => (Some(host), origin.parse::<i64>().ok().filter(|o| *o >= 0)?),
        (Kind::Safari, ..) => return None,
        (_, None, None) => (None, 0),
        (..) => return None,
    };
    Some(Target::Tab { bundle_id, window: window.parse().ok()?, tab: tab.parse().ok()?, host, origin })
}

fn thousandths(position: f64) -> i64 {
    (position * 1000.0).round() as i64
}

fn player_action_script(bundle_id: &str, action: MediaAction, value: Option<f64>) -> Option<String> {
    let command = match action {
        MediaAction::Play => "play".to_string(),
        MediaAction::Pause => "pause".to_string(),
        MediaAction::Next => "next track".to_string(),
        MediaAction::Previous => "previous track".to_string(),
        MediaAction::Seek => format!("set player position to {} / 1000", thousandths(value.filter(|p| p.is_finite() && *p >= 0.0)?)),
        MediaAction::Skip => format!(
            "set np to (player position) + ({} / 1000)\nif np < 0 then set np to 0\nset player position to np",
            thousandths(value.filter(|s| s.is_finite())?)
        ),
        MediaAction::SetVolume | MediaAction::SetMuted | MediaAction::SetRate => return None,
    };
    Some(format!("tell application id {}\n{command}\nreturn 1\nend tell", quoted(bundle_id)))
}

fn tab_action_script(bundle_id: &str, window: i64, tab: i64, host: &str, origin: i64, action: MediaAction, value: Option<f64>) -> Option<String> {
    let value = match action {
        MediaAction::Seek => value.filter(|p| p.is_finite() && *p >= 0.0)?,
        MediaAction::SetVolume => value.filter(|v| (0.0..=1.0).contains(v))?,
        MediaAction::SetMuted => value.filter(|m| *m == 0.0 || *m == 1.0)?,
        MediaAction::Skip => value.filter(|s| s.is_finite())?,
        MediaAction::SetRate => value.filter(|r| r.is_finite() && *r > 0.0)?,
        _ => 0.0,
    };
    let js = quoted(&action_js(action, value, host, origin));
    let kind = TARGETS.iter().find(|(b, _)| *b == bundle_id)?.1;
    let (find, call) = if kind == Kind::Safari {
        (format!("set t to tab {tab} of w"), format!("do JavaScript {js} in t"))
    } else {
        (format!("set t to first tab of w whose id is {tab}"), format!("execute t javascript {js}"))
    };
    Some(format!(
        "tell application id {app}\nset w to first window whose id is {window}\n{find}\nset r to {call}\nreturn r\nend tell",
        app = quoted(bundle_id)
    ))
}

pub fn allow_access(bundle_id: &str) -> Result<(), MediaProblem> {
    if !TARGETS.iter().any(|(b, _)| *b == bundle_id) {
        return Err(MediaProblem::Failed);
    }
    match permission(bundle_id, true) {
        Gate::Proceed => Ok(()),
        Gate::Denied => Err(MediaProblem::NotAllowed),
        Gate::Skip | Gate::NotAsked => Err(MediaProblem::Failed),
    }
}

pub fn control(player: &str, action: MediaAction, value: Option<f64>) -> Result<(), MediaProblem> {
    let target = parse_id(player).ok_or(MediaProblem::Failed)?;
    let (bundle_id, script) = match target {
        Target::Player(bundle_id) => (bundle_id, player_action_script(bundle_id, action, value)),
        Target::Tab { bundle_id, window, tab, host, origin } => {
            (bundle_id, tab_action_script(bundle_id, window, tab, host.unwrap_or_default(), origin, action, value))
        }
    };
    let script = script.ok_or(MediaProblem::Failed)?;
    match permission(bundle_id, false) {
        Gate::Denied => return Err(MediaProblem::NotAllowed),
        Gate::Skip | Gate::NotAsked => return Err(MediaProblem::Failed),
        Gate::Proceed => {}
    }
    control_result(matches!(target, Target::Tab { .. }), run(&script))
}

/// A tab script answers 1 when it acted (Orion writes it as `1.0`). Anything else, or an error that is not about
/// permissions, means the tab or its media is gone or changed.
fn control_result(is_tab: bool, finished: Run) -> Result<(), MediaProblem> {
    match finished {
        Run::Finished { success: true, stdout, .. } if is_tab && stdout.trim().parse::<f64>() != Ok(1.0) => Err(MediaProblem::Gone),
        Run::Finished { success: true, .. } => Ok(()),
        Run::Finished { stderr, .. } => match classify(&stderr) {
            MediaProblem::Failed if is_tab => Err(MediaProblem::Gone),
            problem => Err(problem),
        },
        Run::TimedOut | Run::SpawnFailed => Err(MediaProblem::Failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEPARATOR: &str = "\u{1f}";

    fn fields(values: &[&str]) -> String {
        values.join(SEPARATOR)
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("app-artwork-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn page_scripts_have_no_double_quotes_or_backslashes() {
        for js in [snapshot_js(), action_js(MediaAction::Seek, 12.5, "a.b-c.com", 1_700_000_000_123), action_js(MediaAction::Play, 0.0, "", 0)]
            .into_iter()
            .chain([MediaAction::SetVolume, MediaAction::SetMuted, MediaAction::Skip, MediaAction::SetRate, MediaAction::Next, MediaAction::Previous].map(|a| action_js(a, -0.5, "a.tv", 7)))
        {
            assert!(!js.contains('"') && !js.contains('\\'), "{js}");
        }
    }

    #[test]
    fn music_answer_becomes_a_player_with_seconds() {
        let dir = temp_dir("music-parse");
        *MUSIC_ARTWORK.lock().unwrap() = Some(("ABC".to_string(), None));
        let answer = fields(&["playing", "Song", "Artist", "Album", "242332", "190401", "ABC", ""]);
        let player = parse_player(MUSIC, "Music", &answer, &dir).unwrap();
        assert_eq!(player.id, MUSIC);
        assert_eq!(player.kind, PlayerKind::Music);
        assert_eq!(player.title.as_deref(), Some("Song"));
        assert_eq!(player.duration, Some(242.332));
        assert_eq!(player.position, 190.401);
        assert!(player.playing && player.capabilities.seek && player.artwork.is_none());
    }

    #[test]
    fn spotify_duration_is_milliseconds_and_artwork_must_be_https() {
        let dir = temp_dir("spotify-parse");
        let answer = fields(&["paused", "Song", "", "", "180000", "5500", "spotify:track:1", "https://i.scdn.co/image/abc"]);
        let player = parse_player(SPOTIFY, "Spotify", &answer, &dir).unwrap();
        assert_eq!(player.kind, PlayerKind::Spotify);
        assert_eq!(player.duration, Some(180.0));
        assert_eq!(player.position, 5.5);
        assert!(!player.playing);
        assert_eq!(player.artist, None);
        assert_eq!(player.artwork, Some(Artwork::Url("https://i.scdn.co/image/abc".to_string())));
        let insecure = fields(&["playing", "S", "", "", "", "", "x", "http://example.com/a.jpg"]);
        let player = parse_player(SPOTIFY, "Spotify", &insecure, &dir).unwrap();
        assert_eq!((player.artwork, player.duration), (None, None));
        assert!(parse_player(SPOTIFY, "Spotify", "", &dir).is_none());
    }

    #[test]
    fn tab_lines_become_browser_players() {
        let line = "12:3\t{\"t\":\"Page\",\"h\":\"www.youtube.com\",\"mt\":\"Video\",\"ma\":\"Channel\",\"mb\":\"\",\"art\":\"https://i.ytimg.com/a.jpg\",\"p\":false,\"c\":10.5,\"d\":200,\"r\":1.25,\"o\":1700000000123}";
        let players = parse_tabs("com.apple.Safari", "Safari", &format!("{line}\nnot a line\n"));
        assert_eq!(players.len(), 1);
        let tab = &players[0];
        assert_eq!(tab.id, "com.apple.Safari:12:3:www.youtube.com:1700000000123", "a Safari-style id carries the host and the page load time");
        assert_eq!(tab.title.as_deref(), Some("Video"));
        assert_eq!(tab.host.as_deref(), Some("www.youtube.com"));
        assert_eq!((tab.position, tab.duration, tab.rate, tab.playing), (10.5, Some(200.0), 1.25, true));
        assert!(tab.capabilities.seek && !tab.capabilities.next);
    }

    #[test]
    fn two_tabs_of_one_page_get_distinct_ids_and_a_stable_order() {
        let line = |key: &str, origin: u64| format!("{key}\t{{\"t\":\"Same\",\"h\":\"www.youtube.com\",\"p\":false,\"c\":1,\"d\":9,\"r\":1,\"o\":{origin}}}");
        let out = [line("95:23", 5), line("20:9", 6), line("95:4", 7), line("20:10", 8)].join("\n");
        let ids: Vec<String> = parse_tabs("com.kagi.kagimacOS", "Orion", &out).into_iter().map(|p| p.id).collect();
        assert_eq!(
            ids,
            [
                "com.kagi.kagimacOS:20:9:www.youtube.com:6",
                "com.kagi.kagimacOS:20:10:www.youtube.com:8",
                "com.kagi.kagimacOS:95:4:www.youtube.com:7",
                "com.kagi.kagimacOS:95:23:www.youtube.com:5",
            ],
            "windows listed front to back do not reorder the cards"
        );
    }

    #[test]
    fn a_tab_reports_its_volume_mute_and_the_site_buttons() {
        let line = "1:1\t{\"t\":\"T\",\"h\":\"www.youtube.com\",\"p\":false,\"c\":1,\"d\":90,\"r\":1.5,\"v\":0.4,\"m\":true,\"nx\":1,\"pv\":0}";
        let tab = parse_tab("com.google.Chrome", "Chrome", line, false).unwrap();
        assert_eq!((tab.volume, tab.muted, tab.rate), (Some(0.4), Some(true), 1.5));
        let c = tab.capabilities;
        assert!(c.next && !c.previous && c.volume && c.mute && c.skip && c.rate && c.seek);
        let live = parse_tab("com.google.Chrome", "Chrome", "1:1\t{\"t\":\"T\",\"p\":false,\"c\":1,\"d\":null}", false).unwrap();
        assert!(!live.capabilities.skip && !live.capabilities.seek && !live.capabilities.next);
        assert_eq!((live.volume, live.muted), (None, None));
    }

    #[test]
    fn site_buttons_are_listed_once_and_only_clicked_when_usable() {
        let snapshot = snapshot_js();
        assert!(snapshot.contains("'www.youtube.com':['.ytp-next-button','.ytp-prev-button']"), "{snapshot}");
        assert!(snapshot.contains("'music.youtube.com':['ytmusic-player-bar .next-button'"), "{snapshot}");
        let next = action_js(MediaAction::Next, 0.0, "www.youtube.com", 0);
        assert!(next.contains("var n=f(0);if(!n)return 0;n.click();"), "{next}");
        assert!(action_js(MediaAction::Previous, 0.0, "", 0).contains("var n=f(1);"));
        let tab = |action, value| tab_action_script("com.google.Chrome", 7, 99, "www.youtube.com", 0, action, value);
        assert!(tab(MediaAction::Next, None).is_some());
        assert!(tab(MediaAction::SetVolume, Some(0.25)).unwrap().contains("e.volume=0.25;"));
        assert!(tab(MediaAction::SetMuted, Some(1.0)).unwrap().contains("e.muted=true;"));
        assert!(tab(MediaAction::SetMuted, Some(0.0)).unwrap().contains("e.muted=false;"));
        assert!(tab(MediaAction::SetRate, Some(1.5)).unwrap().contains("e.playbackRate=1.5;"));
        assert!(tab(MediaAction::Skip, Some(-10.0)).unwrap().contains("e.currentTime+(-10)"));
        assert!(tab(MediaAction::SetMuted, Some(0.5)).is_none() && tab(MediaAction::SetRate, Some(0.0)).is_none() && tab(MediaAction::Skip, None).is_none());
    }

    #[test]
    fn music_skips_relative_to_the_player_position() {
        let back = player_action_script(MUSIC, MediaAction::Skip, Some(-10.0)).unwrap();
        assert!(back.contains("(player position) + (-10000 / 1000)") && back.contains("if np < 0 then set np to 0"), "{back}");
        assert!(player_action_script(MUSIC, MediaAction::SetVolume, Some(0.5)).is_none());
    }

    #[test]
    fn a_live_tab_without_media_session_uses_the_page_title_and_cannot_seek() {
        let line = "1:1\t{\"t\":\"Live\",\"h\":\"a.tv\",\"mt\":\"\",\"art\":\"\",\"p\":true,\"c\":3,\"d\":null,\"r\":1}";
        let tab = parse_tab("com.google.Chrome", "Chrome", line, false).unwrap();
        assert_eq!(tab.id, "com.google.Chrome:1:1");
        assert_eq!(tab.title.as_deref(), Some("Live"));
        assert_eq!((tab.duration, tab.playing, tab.capabilities.seek), (None, false, false));
        assert_eq!(tab.artwork, None);
    }

    #[test]
    fn ids_are_parsed_strictly() {
        assert_eq!(parse_id("com.apple.Music"), Some(Target::Player("com.apple.Music")));
        assert_eq!(parse_id("com.google.Chrome:12:345"), Some(Target::Tab { bundle_id: "com.google.Chrome", window: 12, tab: 345, host: None, origin: 0 }));
        assert_eq!(
            parse_id("com.apple.Safari:7:2:www.youtube.com:1700000000123"),
            Some(Target::Tab { bundle_id: "com.apple.Safari", window: 7, tab: 2, host: Some("www.youtube.com"), origin: 1_700_000_000_123 })
        );
        assert_eq!(
            parse_id("com.apple.Safari:7:2::0"),
            Some(Target::Tab { bundle_id: "com.apple.Safari", window: 7, tab: 2, host: Some(""), origin: 0 })
        );
        for bad in [
            "com.google.Chrome", "com.apple.Music:1:2", "com.unknown.App:1:2", "com.google.Chrome:1:x", "com.google.Chrome:1", "com.google.Chrome:1:2\" & quit",
            "com.google.Chrome:1:2:host", "com.apple.Safari:1:2", "com.apple.Safari:1:2:a.tv", "com.apple.Safari:1:2:a.tv:x", "com.apple.Safari:1:2:a'b:5",
            "com.apple.Safari:1:2:a b:5", "com.google.Chrome:1:2:host:5", "",
        ] {
            assert_eq!(parse_id(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn player_scripts_use_integer_thousandths_for_seeking() {
        let seek = player_action_script(MUSIC, MediaAction::Seek, Some(61.2345)).unwrap();
        assert!(seek.contains("set player position to 61235 / 1000"));
        assert!(player_action_script(MUSIC, MediaAction::Seek, None).is_none());
        assert!(player_action_script(MUSIC, MediaAction::Seek, Some(f64::NAN)).is_none());
        assert!(player_action_script(SPOTIFY, MediaAction::Next, None).unwrap().contains("\nnext track\n"));
    }

    #[test]
    fn tab_scripts_find_the_tab_by_index_or_id() {
        let safari = tab_action_script("com.apple.Safari", 7, 2, "a.tv", 1_700_000_000_123, MediaAction::Pause, None).unwrap();
        assert!(safari.contains("first window whose id is 7") && safari.contains("tab 2 of w") && safari.contains("do JavaScript"));
        let chrome = tab_action_script("com.google.Chrome", 7, 99, "", 0, MediaAction::Seek, Some(30.0)).unwrap();
        assert!(chrome.contains("first tab of w whose id is 99") && chrome.contains("execute t javascript") && chrome.contains("e.currentTime=30;"));
        assert!(tab_action_script("com.google.Chrome", 7, 99, "", 0, MediaAction::SetVolume, Some(1.5)).is_none());
        assert!(safari.contains("location.hostname!=='a.tv'"), "{safari}");
        assert!(safari.contains("Math.round(performance.timeOrigin)!==1700000000123"), "{safari}");
        assert!(!chrome.contains("location.hostname") && !chrome.contains("timeOrigin"));
    }

    #[test]
    fn artwork_is_hashed_by_content_and_old_files_are_pruned() {
        assert_eq!(image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("jpg"));
        assert_eq!(image_extension(&[0x89, b'P', b'N', b'G', 1]), Some("png"));
        assert_eq!(image_extension(b"GIF89a"), None);
        assert_eq!(fnv1a(b"a"), fnv1a(b"a"));
        assert_ne!(fnv1a(b"a"), fnv1a(b"b"));
        let dir = temp_dir("prune");
        fs::create_dir_all(&dir).unwrap();
        for index in 0..5 {
            fs::write(dir.join(format!("{index}.jpg")), b"x").unwrap();
        }
        prune(&dir, 3);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        assert!(artwork_file(&dir, "nothing").is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_scripts_separate_fields_with_character_id_9_not_the_tab_class() {
        for kind in [Kind::Safari, Kind::Chromium] {
            let script = tabs_script(kind, "com.apple.Safari", &[]);
            assert!(script.contains("& (character id 9) & r"), "{script}");
            assert!(!script.contains("& tab &"));
        }
    }

    #[test]
    fn a_failed_app_keeps_its_last_players_for_two_polls_and_is_unsettled_meanwhile() {
        let mut known = None;
        let (players, unsettled) = fall_back(&mut known, "b");
        assert!(players.is_empty() && unsettled, "first failure with nothing known: unsettled, not empty-handed");
        let tab = parse_tab("b", "B", "1:1\t{\"t\":\"T\",\"h\":\"a.tv\",\"p\":false,\"c\":1,\"d\":9,\"r\":1}", false).unwrap();
        remember(&mut known, "b", std::slice::from_ref(&tab));
        assert_eq!(fall_back(&mut known, "b"), (vec![tab.clone()], true));
        assert_eq!(fall_back(&mut known, "b"), (vec![tab.clone()], true));
        assert_eq!(fall_back(&mut known, "b"), (Vec::new(), false), "the third failure in a row gives up");
        remember(&mut known, "b", std::slice::from_ref(&tab));
        assert_eq!(fall_back(&mut known, "b").0.len(), 1, "an answer resets the count");
    }

    #[test]
    fn a_tab_action_that_did_not_act_or_cannot_find_the_tab_is_gone() {
        let ok = |out: &str| Run::Finished { success: true, stdout: out.to_string(), stderr: String::new() };
        let err = |text: &str| Run::Finished { success: false, stdout: String::new(), stderr: text.to_string() };
        assert_eq!(control_result(true, ok("1\n")), Ok(()));
        assert_eq!(control_result(true, ok("1.0\n")), Ok(()), "Orion writes a number as a real");
        assert_eq!(control_result(true, ok("-1\n")), Err(MediaProblem::Gone));
        assert_eq!(control_result(true, ok("0\n")), Err(MediaProblem::Gone));
        assert_eq!(control_result(true, err("execution error: Can't get tab 9 of window id 1. (-1728)")), Err(MediaProblem::Gone));
        assert_eq!(control_result(true, err("Not authorized to send Apple events (-1743)")), Err(MediaProblem::NotAllowed));
        assert_eq!(control_result(false, ok("1")), Ok(()));
        assert_eq!(control_result(false, err("boom")), Err(MediaProblem::Failed));
        assert_eq!(control_result(true, Run::TimedOut), Err(MediaProblem::Failed));
    }

    #[test]
    fn the_artwork_script_checks_the_track_before_reading_the_cover() {
        let script = artwork_script("AB12", Path::new("/tmp/x/incoming.tmp"));
        let check = script.find("persistent ID of current track) is not \"AB12\"").unwrap();
        assert!(check < script.find("raw data of artwork").unwrap());
        assert!(script.contains("return \"changed\""));
    }

    #[test]
    fn big_window_and_tab_ids_are_written_without_exponents() {
        let chrome = tabs_script(Kind::Chromium, "com.google.Chrome", &[]);
        assert!(chrome.starts_with("on idtext(n)"), "{chrome}");
        assert!(chrome.contains("set wid to my idtext(id of w)") && chrome.contains("wid & \":\" & (my idtext(id of t))"), "{chrome}");
        assert!(!chrome.contains("as integer) as text"));
    }

    #[test]
    fn each_tab_has_its_own_short_timeout_and_a_skip_list() {
        let script = tabs_script(Kind::Safari, "com.apple.Safari", &["95:18".to_string(), "7:2".to_string()]);
        assert!(script.contains("set skipKeys to {\"95:18\", \"7:2\"}"), "{script}");
        assert!(script.contains("with timeout of 1 second\nset r to do JavaScript"), "{script}");
        assert!(script.contains("if k is not in skipKeys then"));
        assert!(script.contains("if n is -1712 then"));
        assert!(tabs_script(Kind::Chromium, "com.google.Chrome", &[]).contains("set skipKeys to {}"));
    }

    #[test]
    fn a_tab_that_timed_out_is_skipped_for_a_minute_and_the_others_are_read() {
        let out = "95:1\t{\"t\":\"T\",\"h\":\"a.tv\",\"p\":false,\"c\":1,\"d\":9,\"r\":1}\n95:18\t!timeout\n";
        assert_eq!(timed_out_keys(out), ["95:18"]);
        assert_eq!(parse_tabs("com.apple.Safari", "Safari", out).len(), 1, "the marker line is not a player");
        let start = Instant::now();
        let mut stuck = None;
        assert!(skipped_tabs(&mut stuck, "com.apple.Safari", start).is_empty());
        note_stuck(&mut stuck, "com.apple.Safari", out, start);
        assert_eq!(skipped_tabs(&mut stuck, "com.apple.Safari", start + Duration::from_secs(59)), ["95:18"]);
        assert!(skipped_tabs(&mut stuck, "com.google.Chrome", start).is_empty(), "per app");
        assert!(skipped_tabs(&mut stuck, "com.apple.Safari", start + Duration::from_secs(61)).is_empty(), "tried again after a minute");
    }
}
