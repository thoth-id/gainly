//! "Pause media" (ADR-0026). The platform's calls take seconds, so they run on a thread of their
//! own and the result comes back to the control thread as a message. Everything that changes the
//! model happens here, on the control thread: the lists in `State::media_pause` and, for apps
//! that could not be paused, the mutes of their channel. Mutes are not stored; a clean shutdown
//! undoes them (`release`).

use std::any::Any;
use std::io;
use std::mem;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use control::{Context, Descriptor, Feature, Mailbox, Request, spawn_worker};
use model::{
    Command, MixId, PauseHow, PausedMedia, SkipReason, SkippedMedia, State, apply,
};
use platform::{AppAudioTap, AudioApp, MediaOutcome, MediaProblem, MediaReport, PauseMedia};

pub const ID: &str = "builtin.media";

/// What the worker found: each supported app's answer, and which apps were playing sound before
/// anything was paused.
pub struct PauseReport {
    pub reports: Vec<MediaReport>,
    pub outputting: Vec<AudioApp>,
    /// Apps that answered but whose sound is never seen (see `platform::SoundAttribution`).
    pub unattributed: Vec<String>,
}

pub struct ResumeReport {
    pub requested: Vec<String>,
    pub reports: Vec<MediaReport>,
}

enum Report {
    Paused(PauseReport),
    Resumed(ResumeReport),
}

enum Job {
    Pause,
    Resume(Vec<String>),
}

struct MutedSends {
    bundle_id: String,
    channel: String,
    mixes: Vec<MixId>,
}

enum Muting {
    Muted,
    AlreadySilent,
    NoChannel,
}

pub struct MediaRuntime {
    jobs: Sender<Job>,
    in_flight: usize,
    /// A resume came while a pause was still running: resume what it finds too.
    resume_when_idle: bool,
    muted: Vec<MutedSends>,
}

impl MediaRuntime {
    pub fn spawn(media: Arc<dyn PauseMedia>, apps: Arc<dyn AppAudioTap>, mailbox: Mailbox) -> io::Result<MediaRuntime> {
        let jobs = spawn_worker("media", mailbox, move |job, _| match job {
            Job::Pause => {
                // Sampled first: a paused page keeps its audio connection for a while.
                let outputting = apps.outputting_apps();
                let playing: Vec<String> = outputting.iter().map(|a| a.bundle_id.clone()).collect();
                let reports = media.pause(&playing);
                let unattributed = reports.iter().filter(|r| media.sound_unattributed(&r.bundle_id)).map(|r| r.bundle_id.clone()).collect();
                Report::Paused(PauseReport { reports, outputting, unattributed })
            }
            Job::Resume(requested) => {
                let reports = media.resume(&requested);
                Report::Resumed(ResumeReport { requested, reports })
            }
        })?;
        Ok(MediaRuntime { jobs, in_flight: 0, resume_when_idle: false, muted: Vec::new() })
    }

    pub fn pause(&mut self) {
        self.resume_when_idle = false;
        if self.jobs.send(Job::Pause).is_ok() {
            self.in_flight += 1;
        }
    }

    /// Unmutes what we muted (only the sends still muted) and asks the apps we paused to play.
    /// Those stay listed until the answer comes (`finish_resume`), so a failure can be retried.
    pub fn resume(&mut self, state: &mut State) {
        self.resume_when_idle = self.in_flight > 0;
        self.unmute_ours(state);
        let paused: Vec<String> =
            state.media_pause.paused.iter().filter(|p| p.how == PauseHow::Paused).map(|p| p.bundle_id.clone()).collect();
        state.media_pause.paused = state.media_pause.paused.iter().filter(|p| p.how == PauseHow::Paused).cloned().collect();
        state.media_pause.skipped.clear();
        if !paused.is_empty() {
            let _ = self.jobs.send(Job::Resume(paused));
        }
    }

    /// Clean shutdown: the mutes are saved with the state but the list of ours is not, so undo them now.
    pub fn release(&mut self, state: &mut State) {
        self.unmute_ours(state);
    }

    fn unmute_ours(&mut self, state: &mut State) {
        for muted in mem::take(&mut self.muted) {
            for mix in muted.mixes {
                let still_muted = state.channel(&muted.channel).is_some_and(|c| c.sends.get(mix).muted);
                if still_muted {
                    set_mute(state, &muted.channel, mix, false);
                }
            }
        }
        state.media_pause.paused.retain(|p| p.how != PauseHow::Muted);
    }

    /// Drops what resumed from the list; what could not resume stays, with the reason.
    pub fn finish_resume(&mut self, state: &mut State, report: ResumeReport) {
        for bundle_id in &report.requested {
            let problem = report.reports.iter().find(|r| r.bundle_id == *bundle_id).and_then(|r| match r.outcome {
                MediaOutcome::Problem(problem) => Some((r.name.clone(), problem)),
                _ => None,
            });
            match problem {
                Some((name, problem)) => {
                    add_paused(state, bundle_id, &name, PauseHow::Paused);
                    state.media_pause.skipped.push(SkippedMedia { bundle_id: bundle_id.clone(), name, reason: reason_of(problem) });
                }
                None => state.media_pause.paused.retain(|p| p.bundle_id != *bundle_id),
            }
        }
    }

    pub fn finish_pause(&mut self, state: &mut State, report: PauseReport) {
        self.in_flight = self.in_flight.saturating_sub(1);
        let mut skipped = Vec::new();
        for r in &report.reports {
            match r.outcome {
                MediaOutcome::Done => add_paused(state, &r.bundle_id, &r.name, PauseHow::Paused),
                MediaOutcome::Nothing | MediaOutcome::Problem(_) => {}
            }
        }
        for app in &report.outputting {
            let answer = report.reports.iter().find(|r| r.bundle_id == app.bundle_id).map(|r| r.outcome);
            let problem = match answer {
                Some(MediaOutcome::Done) => continue,
                Some(MediaOutcome::Problem(problem)) => Some(problem),
                Some(MediaOutcome::Nothing) | None => None,
            };
            // Making sound while the script found nothing (an iframe, Web Audio) or could not run:
            // silence its channel instead.
            match (self.mute_channel_of(state, &app.bundle_id), problem) {
                (Muting::Muted, _) => add_paused(state, &app.bundle_id, &app.name, PauseHow::Muted),
                (Muting::NoChannel, None) => {
                    skipped.push(SkippedMedia { bundle_id: app.bundle_id.clone(), name: app.name.clone(), reason: SkipReason::NotRouted });
                }
                _ => {}
            }
            if let Some(problem) = problem {
                skipped.push(SkippedMedia { bundle_id: app.bundle_id.clone(), name: app.name.clone(), reason: reason_of(problem) });
            }
        }
        // Their sound is never seen, so a problem with them is always worth showing.
        for r in report.reports.iter().filter(|r| report.unattributed.contains(&r.bundle_id)) {
            if let MediaOutcome::Problem(problem) = r.outcome {
                if !skipped.iter().any(|s| s.bundle_id == r.bundle_id) {
                    skipped.push(SkippedMedia { bundle_id: r.bundle_id.clone(), name: r.name.clone(), reason: reason_of(problem) });
                }
            }
        }
        state.media_pause.skipped = skipped;
        if self.in_flight == 0 && self.resume_when_idle {
            self.resume(state);
        }
    }

    /// Mutes the sends of the app channel that are open now, and remembers which.
    fn mute_channel_of(&mut self, state: &mut State, bundle_id: &str) -> Muting {
        let Some(channel) = state.overrides.iter().find(|o| o.bundle_id == bundle_id).map(|o| o.channel_id.clone()) else {
            return Muting::NoChannel;
        };
        let Some(found) = state.channel(&channel) else { return Muting::NoChannel };
        let open: Vec<MixId> = MixId::ALL.into_iter().filter(|mix| !found.sends.get(*mix).muted).collect();
        if open.is_empty() {
            return Muting::AlreadySilent;
        }
        for mix in &open {
            set_mute(state, &channel, *mix, true);
        }
        match self.muted.iter_mut().find(|m| m.bundle_id == bundle_id && m.channel == channel) {
            Some(existing) => existing.mixes.extend(open),
            None => self.muted.push(MutedSends { bundle_id: bundle_id.to_string(), channel, mixes: open }),
        }
        Muting::Muted
    }
}

impl Feature for MediaRuntime {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["pause-media"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(command, Command::PauseMedia | Command::ResumeMedia)
    }

    /// Starts or ends a media pause. A resume changes mutes right away, so it reaches the engine with the command.
    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        match request.command {
            Command::PauseMedia => self.pause(),
            Command::ResumeMedia => self.resume(ctx.state_mut()),
            _ => {}
        }
        Ok(())
    }

    fn on_report(&mut self, ctx: &mut Context, report: Box<dyn Any + Send>) {
        let Some(report) = control::take_report::<Report>(ID, report) else { return };
        let before = ctx.state().clone();
        match report {
            Report::Paused(report) => {
                self.finish_pause(ctx.state_mut(), report);
                ctx.sync_audio(&before);
            }
            Report::Resumed(report) => self.finish_resume(ctx.state_mut(), report),
        }
        ctx.commit(&before);
    }

    /// Undoes the mutes of a pause, so a quit while paused does not leave them in the saved state.
    fn stop(&mut self, ctx: &mut Context) {
        let before = ctx.state().clone();
        self.release(ctx.state_mut());
        ctx.commit(&before);
    }
}

fn set_mute(state: &mut State, channel: &str, mix: MixId, muted: bool) {
    let _ = apply(state, Command::SetMute { channel: channel.to_string(), mix, muted });
}

fn add_paused(state: &mut State, bundle_id: &str, name: &str, how: PauseHow) {
    let paused = &mut state.media_pause.paused;
    match paused.iter_mut().find(|p| p.bundle_id == bundle_id) {
        Some(existing) => {
            if existing.how == PauseHow::Muted {
                existing.how = how;
            }
        }
        None => paused.push(PausedMedia { bundle_id: bundle_id.to_string(), name: name.to_string(), how }),
    }
}

fn reason_of(problem: MediaProblem) -> SkipReason {
    match problem {
        MediaProblem::JavascriptOff => SkipReason::JavascriptOff,
        MediaProblem::NotAllowed => SkipReason::NotAllowed,
        MediaProblem::Failed | MediaProblem::Gone | MediaProblem::NotAsked => SkipReason::Failed,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{self, Receiver};

    use model::MediaPause;

    use super::*;

    fn runtime() -> (MediaRuntime, Receiver<Job>) {
        let (jobs, queue) = mpsc::channel();
        (MediaRuntime { jobs, in_flight: 0, resume_when_idle: false, muted: Vec::new() }, queue)
    }

    fn report(bundle_id: &str, outcome: MediaOutcome) -> MediaReport {
        MediaReport { bundle_id: bundle_id.to_string(), name: bundle_id.to_string(), outcome }
    }

    fn playing(bundle_id: &str) -> AudioApp {
        AudioApp { bundle_id: bundle_id.to_string(), name: bundle_id.to_string(), pid: 1 }
    }

    fn state() -> State {
        let mut state = State::new();
        apply(&mut state, Command::AddChannel { name: "Browser".into() }).unwrap();
        let channel = state.channels.last().unwrap().id.clone();
        apply(
            &mut state,
            Command::SetOverride { bundle_id: "org.mozilla.firefox".into(), app_name: "Firefox".into(), channel: Some(channel) },
        )
        .unwrap();
        state
    }

    fn firefox_sends(state: &State) -> [bool; 3] {
        let sends = &state.channels.last().unwrap().sends;
        MixId::ALL.map(|mix| sends.get(mix).muted)
    }

    #[test]
    fn scripted_apps_are_paused_and_resumed_by_bundle_id() {
        let (mut media, queue) = runtime();
        let mut state = state();
        media.pause();
        assert!(matches!(queue.try_recv(), Ok(Job::Pause)));
        let reports = vec![
            report("com.spotify.client", MediaOutcome::Done),
            report("com.apple.Safari", MediaOutcome::Nothing),
        ];
        media.finish_pause(&mut state, PauseReport { reports, outputting: vec![playing("com.spotify.client")], unattributed: vec![] });
        assert_eq!(state.media_pause.paused.len(), 1);
        assert_eq!(state.media_pause.paused[0].how, PauseHow::Paused);
        assert!(state.media_pause.skipped.is_empty());

        media.resume(&mut state);
        match queue.try_recv() {
            Ok(Job::Resume(ids)) => assert_eq!(ids, ["com.spotify.client"]),
            _ => panic!("expected a resume job"),
        }
        assert_eq!(state.media_pause.paused.len(), 1, "stays listed until the answer");
        let resumed = ResumeReport { requested: vec!["com.spotify.client".into()], reports: vec![report("com.spotify.client", MediaOutcome::Done)] };
        media.finish_resume(&mut state, resumed);
        assert_eq!(state.media_pause, MediaPause::default());
    }

    #[test]
    fn a_failed_resume_stays_listed_with_its_reason() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports: vec![report("com.spotify.client", MediaOutcome::Done)], outputting: vec![], unattributed: vec![] });
        media.resume(&mut state);
        let failed = ResumeReport {
            requested: vec!["com.spotify.client".into()],
            reports: vec![report("com.spotify.client", MediaOutcome::Problem(MediaProblem::Failed))],
        };
        media.finish_resume(&mut state, failed);
        assert_eq!(state.media_pause.paused.len(), 1);
        assert_eq!(state.media_pause.skipped[0].reason, SkipReason::Failed);
        let quit = ResumeReport { requested: vec!["com.spotify.client".into()], reports: vec![] };
        media.finish_resume(&mut state, quit);
        assert!(state.media_pause.paused.is_empty(), "an app that quit has nothing to resume");
    }

    #[test]
    fn an_app_making_sound_after_a_script_found_nothing_is_muted_or_not_routed() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        let reports = vec![
            report("org.mozilla.firefox", MediaOutcome::Nothing),
            report("com.google.Chrome", MediaOutcome::Nothing),
            report("com.apple.Music", MediaOutcome::Nothing),
        ];
        let outputting = vec![playing("org.mozilla.firefox"), playing("com.google.Chrome")];
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports, outputting, unattributed: vec![] });
        let ids: Vec<&str> = state.media_pause.paused.iter().map(|p| p.bundle_id.as_str()).collect();
        assert_eq!(ids, ["org.mozilla.firefox"]);
        assert_eq!(state.media_pause.paused[0].how, PauseHow::Muted);
        let skipped: Vec<(&str, SkipReason)> = state.media_pause.skipped.iter().map(|s| (s.bundle_id.as_str(), s.reason)).collect();
        assert_eq!(skipped, [("com.google.Chrome", SkipReason::NotRouted)]);
    }

    #[test]
    fn problems_of_apps_whose_sound_is_unseen_are_reported_without_outputting() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        let reports = vec![
            report("com.apple.Safari", MediaOutcome::Problem(MediaProblem::JavascriptOff)),
            report("com.google.Chrome", MediaOutcome::Problem(MediaProblem::JavascriptOff)),
        ];
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports, outputting: vec![], unattributed: vec!["com.apple.Safari".into()] });
        let skipped: Vec<(&str, SkipReason)> = state.media_pause.skipped.iter().map(|s| (s.bundle_id.as_str(), s.reason)).collect();
        assert_eq!(skipped, [("com.apple.Safari", SkipReason::JavascriptOff)]);
    }

    #[test]
    fn pause_resume_pause_in_quick_succession_ends_paused() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        media.pause();
        media.resume(&mut state);
        media.pause();
        for _ in 0..2 {
            media.finish_pause(&mut state, PauseReport { reports: vec![report("com.apple.Music", MediaOutcome::Done)], outputting: vec![], unattributed: vec![] });
        }
        assert_eq!(state.media_pause.paused.len(), 1);
    }

    #[test]
    fn release_unmutes_only_what_is_still_muted() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports: vec![], outputting: vec![playing("org.mozilla.firefox")], unattributed: vec![] });
        let channel = state.channels.last().unwrap().id.clone();
        apply(&mut state, Command::SetMute { channel, mix: MixId::Stream, muted: false }).unwrap();
        media.release(&mut state);
        assert_eq!(firefox_sends(&state), [false, false, false]);
        assert!(state.media_pause.paused.is_empty());
    }

    #[test]
    fn a_second_pause_merges_with_what_is_paused() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        for bundle in ["com.spotify.client", "com.apple.Music", "com.spotify.client"] {
            media.pause();
            media.finish_pause(&mut state, PauseReport { reports: vec![report(bundle, MediaOutcome::Done)], outputting: vec![], unattributed: vec![] });
        }
        let ids: Vec<&str> = state.media_pause.paused.iter().map(|p| p.bundle_id.as_str()).collect();
        assert_eq!(ids, ["com.spotify.client", "com.apple.Music"]);
    }

    #[test]
    fn an_app_that_cannot_be_scripted_is_muted_on_its_channel_and_unmuted_on_resume() {
        let (mut media, queue) = runtime();
        let mut state = state();
        let channel = state.channels.last().unwrap().id.clone();
        apply(&mut state, Command::SetMute { channel, mix: MixId::Chat, muted: true }).unwrap();

        media.pause();
        media.finish_pause(&mut state, PauseReport { reports: vec![], outputting: vec![playing("org.mozilla.firefox")], unattributed: vec![] });
        assert_eq!(firefox_sends(&state), [true, true, true]);
        assert_eq!(state.media_pause.paused, [PausedMedia { bundle_id: "org.mozilla.firefox".into(), name: "org.mozilla.firefox".into(), how: PauseHow::Muted }]);

        // The user unmutes Stream by hand meanwhile: resume leaves it alone, and keeps Chat muted as it was.
        let channel = state.channels.last().unwrap().id.clone();
        apply(&mut state, Command::SetMute { channel, mix: MixId::Stream, muted: false }).unwrap();
        media.resume(&mut state);
        assert_eq!(firefox_sends(&state), [false, true, false]);
        assert!(queue.try_iter().all(|job| !matches!(job, Job::Resume(_))), "nothing was paused by script");
    }

    #[test]
    fn pausing_twice_does_not_make_resume_unmute_what_the_user_muted() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        for _ in 0..2 {
            media.pause();
            media.finish_pause(&mut state, PauseReport { reports: vec![], outputting: vec![playing("org.mozilla.firefox")], unattributed: vec![] });
        }
        assert_eq!(state.media_pause.paused.len(), 1);
        media.resume(&mut state);
        assert_eq!(firefox_sends(&state), [false, false, false]);
    }

    #[test]
    fn an_app_outside_every_channel_is_skipped_as_not_routed() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports: vec![], outputting: vec![playing("com.example.Player")], unattributed: vec![] });
        assert!(state.media_pause.paused.is_empty());
        assert_eq!(state.media_pause.skipped[0].reason, SkipReason::NotRouted);
    }

    #[test]
    fn script_problems_matter_only_for_apps_making_sound_and_fall_back_to_muting() {
        let (mut media, _queue) = runtime();
        let mut state = state();
        let reports = vec![
            report("org.mozilla.firefox", MediaOutcome::Problem(MediaProblem::JavascriptOff)),
            report("com.google.Chrome", MediaOutcome::Problem(MediaProblem::JavascriptOff)),
            report("com.apple.Safari", MediaOutcome::Problem(MediaProblem::NotAllowed)),
        ];
        let outputting = vec![playing("org.mozilla.firefox"), playing("com.apple.Safari")];
        media.pause();
        media.finish_pause(&mut state, PauseReport { reports, outputting, unattributed: vec![] });
        let skipped: Vec<(&str, SkipReason)> = state.media_pause.skipped.iter().map(|s| (s.bundle_id.as_str(), s.reason)).collect();
        assert_eq!(skipped, [("org.mozilla.firefox", SkipReason::JavascriptOff), ("com.apple.Safari", SkipReason::NotAllowed)]);
        assert_eq!(state.media_pause.paused.len(), 1, "only the routed one could be muted");
        assert_eq!(state.media_pause.paused[0].how, PauseHow::Muted);
    }

    #[test]
    fn a_resume_during_a_pause_applies_when_the_report_arrives() {
        let (mut media, queue) = runtime();
        let mut state = state();
        media.pause();
        media.resume(&mut state);
        media.finish_pause(&mut state, PauseReport { reports: vec![report("com.apple.Music", MediaOutcome::Done)], outputting: vec![], unattributed: vec![] });
        assert!(queue.try_iter().any(|job| matches!(job, Job::Resume(ids) if ids == ["com.apple.Music"])));
    }
}
