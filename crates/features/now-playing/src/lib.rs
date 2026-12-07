//! The Now Playing page (ADR-0031). While at least one WebSocket connection watches, a worker
//! thread reads what the music apps, browser tabs and other apps are playing about every 1.5 s
//! and the result comes back to the control thread as a message, which puts it in
//! `State::now_playing`. The platform calls take seconds, so they never run on the control or
//! audio threads. Nothing here is stored.

use std::any::Any;
use std::collections::HashSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use control::{Context, Descriptor, Feature, Mailbox, Request, spawn_worker};
use model::{Command, MediaAction, Meters, Player, PlayerCapabilities, PlayerHint, PlayerSource, PlayerState, State};
use platform::{AppAudioTap, Artwork, AudioApp, MediaProblem, NowPlaying, NowPlayingSnapshot, PlayerInfo, PlayerKind};

pub const ID: &str = "builtin.now-playing";

const POLL_EVERY: Duration = Duration::from_millis(1500);
/// Apps need a moment to show the effect of a command before they are read again.
const SETTLE: Duration = Duration::from_millis(150);

/// What the worker read. Channels are filled in on the control thread, which owns the routing.
pub struct NowPlayingReport {
    /// None when the worker failed: the page keeps what it shows.
    pub players: Option<Vec<Player>>,
    /// When the reading started, in ms since the Unix epoch: a track keeps playing while the apps answer.
    pub at_ms: u64,
    /// How many jobs this reading answers (queued jobs are batched).
    pub jobs: usize,
}

/// How far a steady track's position may differ from `position + rate * elapsed` and still count as unchanged.
const PLAYING_TOLERANCE_SECS: f64 = 1.5;
/// A paused track has not moved, but the user may have nudged it.
const PAUSED_TOLERANCE_SECS: f64 = 0.5;

enum Job {
    Read,
    Allow(String),
    Act { player: String, action: MediaAction, value: Option<f64> },
}

pub struct NowPlayingRuntime {
    jobs: Sender<Job>,
    watchers: HashSet<u64>,
    /// Jobs whose report has not come back. Every job sends exactly one.
    pending: usize,
    next_read: Instant,
}

impl NowPlayingRuntime {
    pub fn spawn(
        media: Arc<dyn NowPlaying>,
        apps: Arc<dyn AppAudioTap>,
        artwork_dir: PathBuf,
        mailbox: Mailbox,
    ) -> io::Result<NowPlayingRuntime> {
        let jobs = spawn_worker("now-playing", mailbox, move |first, queue| {
            let mut batch = vec![first];
            batch.extend(queue.try_iter());
            let jobs = batch.len();
            let allows: Vec<String> = batch
                .iter()
                .filter_map(|job| match job {
                    Job::Allow(bundle_id) => Some(bundle_id.clone()),
                    _ => None,
                })
                .collect();
            let acts = acts_of(batch);
            let read = guarded(|| {
                for bundle_id in &allows {
                    if let Err(problem) = media.allow_access(bundle_id) {
                        tracing::debug!(bundle_id, ?problem, "media access was not granted");
                    }
                }
                for (player, action, value) in &acts {
                    if let Err(problem) = media.control(player, *action, *value) {
                        tracing::debug!(player, ?problem, "media control failed");
                    }
                }
                if !acts.is_empty() {
                    thread::sleep(SETTLE);
                }
                let at_ms = now_ms();
                let found = media.snapshot(&artwork_dir);
                let outputting = apps.outputting_apps();
                (merge(found, &outputting, |bundle_id| media.sound_unattributed(bundle_id)), at_ms)
            });
            let (players, at_ms) = match read {
                Some((players, at_ms)) => (Some(players), at_ms),
                None => (None, now_ms()),
            };
            NowPlayingReport { players, at_ms, jobs }
        })?;
        Ok(NowPlayingRuntime { jobs, watchers: HashSet::new(), pending: 0, next_read: Instant::now() })
    }

    /// Counts the connection in or out. Commands over HTTP have no connection to own the watch.
    pub fn watch(&mut self, owner: Option<u64>, enabled: bool, state: &mut State) -> Result<(), String> {
        let owner = owner.ok_or_else(|| "watchNowPlaying needs a WebSocket connection".to_string())?;
        if enabled {
            if self.watchers.is_empty() {
                self.next_read = Instant::now();
            }
            self.watchers.insert(owner);
        } else {
            self.watchers.remove(&owner);
        }
        self.sync(state);
        Ok(())
    }

    pub fn disconnected(&mut self, owner: u64, state: &mut State) {
        if self.watchers.remove(&owner) {
            self.sync(state);
        }
    }

    fn sync(&self, state: &mut State) {
        let watching = !self.watchers.is_empty();
        state.now_playing.watching = watching;
        if !watching {
            state.now_playing.players.clear();
            state.now_playing.updated_at = 0;
        }
    }

    pub fn allow(&mut self, bundle_id: String) {
        if self.jobs.send(Job::Allow(bundle_id)).is_ok() {
            self.pending += 1;
        }
    }

    pub fn act(&mut self, player: String, action: MediaAction, value: Option<f64>) {
        if self.jobs.send(Job::Act { player, action, value }).is_ok() {
            self.pending += 1;
        }
    }

    pub fn poll(&mut self, now: Instant) {
        if self.watchers.is_empty() || self.pending > 0 || now < self.next_read {
            return;
        }
        if self.jobs.send(Job::Read).is_ok() {
            self.pending += 1;
        }
    }

    /// Puts a reading in the model. Returns without a change when nobody watches any more or
    /// nothing differs, so steady playback or a quiet page does not publish a state every 1.5 s.
    pub fn finish(&mut self, state: &mut State, report: NowPlayingReport) {
        self.pending = self.pending.saturating_sub(report.jobs);
        self.next_read = Instant::now() + POLL_EVERY;
        let Some(mut players) = report.players else { return };
        if self.watchers.is_empty() {
            return;
        }
        link_channels(&mut players, state);
        let elapsed_ms = report.at_ms.saturating_sub(state.now_playing.updated_at);
        if !steady(&state.now_playing.players, &players, elapsed_ms) {
            state.now_playing.players = players;
            state.now_playing.updated_at = report.at_ms;
        }
    }

    pub fn relink(&self, state: &mut State) {
        let mut players = std::mem::take(&mut state.now_playing.players);
        link_channels(&mut players, state);
        state.now_playing.players = players;
    }
}

impl Feature for NowPlayingRuntime {
    fn descriptor(&self) -> Descriptor {
        Descriptor { id: ID, version: env!("CARGO_PKG_VERSION"), capabilities: &["now-playing"] }
    }

    fn params_only(&self, command: &Command) -> bool {
        matches!(command, Command::WatchNowPlaying { .. } | Command::AllowMediaAccess { .. } | Command::MediaControl { .. })
    }

    /// Counts a connection's watch, sends a media command to its player and keeps the players'
    /// channels in step with the routing. Without the worker (tests) a watch is accepted and ignored.
    fn after_command(&mut self, ctx: &mut Context, request: &Request, _before: &State) -> Result<(), String> {
        match &request.command {
            Command::WatchNowPlaying { enabled } => return self.watch(request.owner, *enabled, ctx.state_mut()),
            Command::MediaControl { player, action, position, volume, muted, seconds, rate } => {
                let value = match action {
                    MediaAction::Seek => *position,
                    MediaAction::SetVolume => *volume,
                    MediaAction::SetMuted => muted.map(|m| if m { 1.0 } else { 0.0 }),
                    MediaAction::Skip => *seconds,
                    MediaAction::SetRate => *rate,
                    MediaAction::Play | MediaAction::Pause | MediaAction::Next | MediaAction::Previous => None,
                };
                self.act(player.clone(), *action, value)
            }
            Command::AllowMediaAccess { bundle_id } => self.allow(bundle_id.clone()),
            _ => self.relink(ctx.state_mut()),
        }
        Ok(())
    }

    fn on_report(&mut self, ctx: &mut Context, report: Box<dyn Any + Send>) {
        let Some(report) = control::take_report::<NowPlayingReport>(ID, report) else { return };
        let before = ctx.state().clone();
        self.finish(ctx.state_mut(), report);
        ctx.commit(&before);
    }

    fn tick(&mut self, _ctx: &mut Context, now: Instant, _meters: &mut Meters) {
        self.poll(now);
    }

    fn connection_closed(&mut self, ctx: &mut Context, connection: u64) {
        let before = ctx.state().clone();
        self.disconnected(connection, ctx.state_mut());
        ctx.commit(&before);
    }
}

/// Runs a worker job, so a panic costs one reading and not the polling.
fn guarded<T>(job: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
        Ok(value) => Some(value),
        Err(_) => {
            tracing::error!("the now playing worker panicked, skipping this reading");
            None
        }
    }
}

type Act = (String, MediaAction, Option<f64>);

/// The actions of the queued jobs in order. A seek is dropped when a later one aims at the same player.
fn acts_of(batch: Vec<Job>) -> Vec<Act> {
    let acts: Vec<Act> = batch
        .into_iter()
        .filter_map(|job| match job {
            Job::Act { player, action, value } => Some((player, action, value)),
            Job::Read | Job::Allow(_) => None,
        })
        .collect();
    let superseded = |index: usize| {
        let (player, action, _) = &acts[index];
        matches!(action, MediaAction::Seek | MediaAction::SetVolume | MediaAction::SetRate) && acts[index + 1..].iter().any(|(p, a, _)| p == player && a == action)
    };
    (0..acts.len()).filter(|i| !superseded(*i)).map(|i| acts[i].clone()).collect()
}

/// True when the new reading says what the old one already said: the same players in the same
/// order, and each position where playing at its rate since the old reading would put it.
fn steady(old: &[Player], new: &[Player], elapsed_ms: u64) -> bool {
    old.len() == new.len() && old.iter().zip(new).all(|(o, n)| same_playback(o, n, elapsed_ms))
}

fn same_playback(old: &Player, new: &Player, elapsed_ms: u64) -> bool {
    let mut moved = new.clone();
    moved.position = old.position;
    if moved != *old {
        return false;
    }
    let playing = old.state == PlayerState::Playing;
    let mut expected = if playing { old.position + old.rate * elapsed_ms as f64 / 1000.0 } else { old.position };
    if let Some(duration) = old.duration {
        expected = expected.min(duration);
    }
    let tolerance = if playing { PLAYING_TOLERANCE_SECS } else { PAUSED_TOLERANCE_SECS };
    (new.position - expected).abs() <= tolerance
}

fn link_channels(players: &mut [Player], state: &State) {
    for player in players {
        player.channel = state.overrides.iter().find(|o| o.bundle_id == player.bundle_id).map(|o| o.channel_id.clone());
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn hint_of(problem: MediaProblem) -> Option<PlayerHint> {
    match problem {
        MediaProblem::JavascriptOff => Some(PlayerHint::JavascriptOff),
        MediaProblem::NotAllowed => Some(PlayerHint::NotAllowed),
        MediaProblem::NotAsked => Some(PlayerHint::NotAsked),
        MediaProblem::Failed | MediaProblem::Gone => None,
    }
}

fn artwork_url(artwork: Option<Artwork>) -> Option<String> {
    artwork.map(|a| match a {
        Artwork::Url(url) => url,
        Artwork::Cached(id) => format!("/artwork/{id}"),
    })
}

fn model_player(info: PlayerInfo) -> Player {
    Player {
        id: info.id,
        source: match info.kind {
            PlayerKind::Music => PlayerSource::Music,
            PlayerKind::Spotify => PlayerSource::Spotify,
            PlayerKind::Browser => PlayerSource::Browser,
        },
        bundle_id: info.bundle_id,
        app_name: info.app_name,
        title: info.title,
        artist: info.artist,
        album: info.album,
        host: info.host,
        artwork_url: artwork_url(info.artwork),
        state: if info.playing { PlayerState::Playing } else { PlayerState::Paused },
        position: info.position,
        duration: info.duration,
        rate: info.rate,
        volume: info.volume,
        muted: info.muted,
        channel: None,
        capabilities: info.capabilities,
        hint: info.hint.and_then(hint_of),
    }
}

fn app_entry(app: &AudioApp) -> Player {
    Player {
        id: format!("app:{}", app.bundle_id),
        source: PlayerSource::App,
        bundle_id: app.bundle_id.clone(),
        app_name: app.name.clone(),
        title: None,
        artist: None,
        album: None,
        host: None,
        artwork_url: None,
        state: PlayerState::Playing,
        position: 0.0,
        duration: None,
        rate: 1.0,
        volume: None,
        muted: None,
        channel: None,
        capabilities: PlayerCapabilities::default(),
        hint: None,
    }
}

/// The platform's players plus an entry for every app making sound that none of them covers. An
/// app that could not be asked is listed only when it makes sound (or its sound is never seen),
/// like the pause report, so a closed-off browser nobody uses does not show. An app whose answer
/// failed a moment ago (`unsettled`) keeps its last players and never turns into a plain app entry.
fn merge(found: NowPlayingSnapshot, outputting: &[AudioApp], unattributed: impl Fn(&str) -> bool) -> Vec<Player> {
    let NowPlayingSnapshot { players: infos, unsettled } = found;
    let mut players: Vec<Player> = infos
        .into_iter()
        .filter(|info| info.hint.is_none() || unattributed(&info.bundle_id) || outputting.iter().any(|a| a.bundle_id == info.bundle_id))
        .map(model_player)
        .collect();
    let others: Vec<Player> = outputting
        .iter()
        .filter(|app| !players.iter().any(|p| p.bundle_id == app.bundle_id) && !unsettled.contains(&app.bundle_id))
        .map(app_entry)
        .collect();
    players.extend(others);
    players
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    fn info(id: &str, bundle_id: &str, hint: Option<MediaProblem>) -> PlayerInfo {
        PlayerInfo {
            id: id.to_string(),
            kind: PlayerKind::Browser,
            bundle_id: bundle_id.to_string(),
            app_name: bundle_id.to_string(),
            title: Some("T".to_string()),
            artist: None,
            album: None,
            host: None,
            artwork: None,
            playing: true,
            position: 2.0,
            duration: Some(10.0),
            rate: 1.0,
            volume: None,
            muted: None,
            capabilities: PlayerCapabilities { play: true, pause: true, seek: true, ..Default::default() },
            hint,
        }
    }

    fn snap(players: Vec<PlayerInfo>) -> NowPlayingSnapshot {
        NowPlayingSnapshot { players, unsettled: vec![] }
    }

    fn app(bundle_id: &str) -> AudioApp {
        AudioApp { bundle_id: bundle_id.to_string(), name: bundle_id.to_string(), pid: 1 }
    }

    fn runtime() -> (NowPlayingRuntime, mpsc::Receiver<Job>) {
        let (jobs, queue) = mpsc::channel();
        (NowPlayingRuntime { jobs, watchers: HashSet::new(), pending: 0, next_read: Instant::now() }, queue)
    }

    fn report(players: Vec<Player>, at_ms: u64) -> NowPlayingReport {
        NowPlayingReport { players: Some(players), at_ms, jobs: 1 }
    }

    #[test]
    fn apps_making_sound_without_a_player_get_an_entry_without_track_data() {
        let infos = vec![info("com.google.Chrome:1:2", "com.google.Chrome", None)];
        let players = merge(NowPlayingSnapshot { players: infos, unsettled: vec![] }, &[app("com.google.Chrome"), app("org.mozilla.firefox")], |_| false);
        let ids: Vec<&str> = players.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["com.google.Chrome:1:2", "app:org.mozilla.firefox"]);
        let firefox = &players[1];
        assert_eq!((firefox.source, firefox.title.clone(), firefox.duration, firefox.capabilities), (PlayerSource::App, None, None, PlayerCapabilities::default()));
    }

    #[test]
    fn a_refused_app_is_listed_only_when_it_makes_sound_or_cannot_be_heard() {
        let refused = || vec![info("com.google.Chrome", "com.google.Chrome", Some(MediaProblem::JavascriptOff)), info("com.apple.Safari", "com.apple.Safari", Some(MediaProblem::NotAllowed))];
        assert!(merge(snap(refused()), &[], |_| false).is_empty());
        let heard = merge(snap(refused()), &[app("com.google.Chrome")], |_| false);
        assert_eq!(heard.len(), 1);
        assert_eq!((heard[0].hint, heard[0].id.as_str()), (Some(PlayerHint::JavascriptOff), "com.google.Chrome"));
        let safari = merge(snap(refused()), &[], |bundle_id| bundle_id == "com.apple.Safari");
        assert_eq!(safari[0].hint, Some(PlayerHint::NotAllowed));
    }

    #[test]
    fn a_browser_that_failed_a_moment_ago_never_turns_into_a_plain_app_card() {
        let unsettled = NowPlayingSnapshot { players: vec![], unsettled: vec!["com.google.Chrome".into()] };
        let players = merge(unsettled, &[app("com.google.Chrome"), app("org.mozilla.firefox")], |_| false);
        let ids: Vec<&str> = players.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["app:org.mozilla.firefox"], "Chrome is left out while it is unsettled");
        let settled = merge(snap(vec![]), &[app("com.google.Chrome")], |_| false);
        assert_eq!(settled[0].id, "app:com.google.Chrome", "a browser with truly no media tab is a plain app");
    }

    #[test]
    fn an_app_not_asked_yet_is_listed_while_it_makes_sound_and_always_when_its_sound_is_unattributed() {
        let not_asked = || vec![info("com.google.Chrome", "com.google.Chrome", Some(MediaProblem::NotAsked)), info("com.apple.Safari", "com.apple.Safari", Some(MediaProblem::NotAsked))];
        assert!(merge(snap(not_asked()), &[], |_| false).is_empty());
        let playing = merge(snap(not_asked()), &[app("com.google.Chrome")], |_| false);
        assert_eq!((playing.len(), playing[0].hint), (1, Some(PlayerHint::NotAsked)));
        let safari = merge(snap(not_asked()), &[], |b| b == "com.apple.Safari");
        assert_eq!(safari[0].id, "com.apple.Safari");
    }

    #[test]
    fn artwork_ids_become_core_paths_and_urls_stay() {
        assert_eq!(artwork_url(Some(Artwork::Cached("ab12".into()))), Some("/artwork/ab12".to_string()));
        assert_eq!(artwork_url(Some(Artwork::Url("https://x.test/a.jpg".into()))), Some("https://x.test/a.jpg".to_string()));
        assert_eq!(artwork_url(None), None);
    }

    #[test]
    fn polling_runs_only_while_watched_and_never_overlaps() {
        let (mut np, queue) = runtime();
        let mut state = State::new();
        np.poll(Instant::now());
        assert!(queue.try_recv().is_err(), "nobody watches");
        np.watch(Some(1), true, &mut state).unwrap();
        np.watch(Some(2), true, &mut state).unwrap();
        assert!(state.now_playing.watching);
        np.poll(Instant::now());
        assert!(matches!(queue.try_recv(), Ok(Job::Read)));
        np.poll(Instant::now());
        assert!(queue.try_recv().is_err(), "a reading is still running");
        np.finish(&mut state, report(Vec::new(), 5));
        np.poll(Instant::now());
        assert!(queue.try_recv().is_err(), "the next reading waits 1.5 s");
        np.poll(Instant::now() + POLL_EVERY);
        assert!(matches!(queue.try_recv(), Ok(Job::Read)));
    }

    #[test]
    fn the_watch_belongs_to_the_connection() {
        let (mut np, _queue) = runtime();
        let mut state = State::new();
        assert!(np.watch(None, true, &mut state).is_err());
        np.watch(Some(1), true, &mut state).unwrap();
        np.watch(Some(2), true, &mut state).unwrap();
        np.finish(&mut state, report(vec![model_player(info("a", "x", None))], 9));
        assert_eq!((state.now_playing.players.len(), state.now_playing.updated_at), (1, 9));
        np.disconnected(1, &mut state);
        assert!(state.now_playing.watching, "another connection still watches");
        np.disconnected(2, &mut state);
        assert!(!state.now_playing.watching);
        assert!(state.now_playing.players.is_empty() && state.now_playing.updated_at == 0);
        np.finish(&mut state, report(vec![model_player(info("a", "x", None))], 10));
        assert!(state.now_playing.players.is_empty(), "a late reading is dropped");
    }

    #[test]
    fn an_unchanged_reading_keeps_the_state_as_it_was() {
        let (mut np, _queue) = runtime();
        let mut state = State::new();
        np.watch(Some(1), true, &mut state).unwrap();
        np.finish(&mut state, report(vec![model_player(info("a", "x", None))], 1));
        let before = state.clone();
        np.finish(&mut state, report(vec![model_player(info("a", "x", None))], 2));
        assert_eq!(state, before);
        let mut moved = model_player(info("a", "x", None));
        moved.position = 30.0;
        np.finish(&mut state, report(vec![moved], 3));
        assert_eq!((state.now_playing.players[0].position, state.now_playing.updated_at), (30.0, 3));
    }

    fn playing_at(position: f64) -> Player {
        let mut player = model_player(info("a", "x", None));
        player.position = position;
        player.duration = Some(300.0);
        player
    }

    #[test]
    fn steady_playback_publishes_nothing_and_a_jump_or_a_stall_does() {
        let old = [playing_at(10.0)];
        assert!(steady(&old, &[playing_at(11.5)], 1500), "moved by rate * elapsed");
        assert!(steady(&old, &[playing_at(12.4)], 1500), "within the tolerance");
        assert!(!steady(&old, &[playing_at(40.0)], 1500), "a seek");
        assert!(!steady(&old, &[playing_at(10.0)], 6000), "stalled for 6 s");
        let mut slow = old.clone();
        slow[0].rate = 0.5;
        let mut half = playing_at(11.0);
        half.rate = 0.5;
        assert!(steady(&slow, &[half], 2000), "half speed moves half as far");
        let mut paused = playing_at(10.0);
        paused.state = PlayerState::Paused;
        assert!(steady(std::slice::from_ref(&paused), std::slice::from_ref(&paused), 9000));
        let mut nudged = paused.clone();
        nudged.position = 11.0;
        assert!(!steady(std::slice::from_ref(&paused), &[nudged], 9000));
        let mut renamed = playing_at(11.5);
        renamed.title = Some("Other".into());
        assert!(!steady(&old, &[renamed], 1500), "any other change publishes");
        assert!(!steady(&old, &[], 1500));
    }

    #[test]
    fn a_playing_track_is_published_again_only_when_it_leaves_its_course() {
        let (mut np, _queue) = runtime();
        let mut state = State::new();
        np.watch(Some(1), true, &mut state).unwrap();
        np.finish(&mut state, report(vec![playing_at(10.0)], 1_000));
        let before = state.clone();
        np.finish(&mut state, report(vec![playing_at(11.5)], 2_500));
        assert_eq!(state, before, "steady playback keeps the first reading");
        np.finish(&mut state, report(vec![playing_at(50.0)], 4_000));
        assert_eq!((state.now_playing.players[0].position, state.now_playing.updated_at), (50.0, 4_000));
    }

    #[test]
    fn queued_seeks_for_a_player_collapse_to_the_last_one() {
        let seek = |player: &str, at: f64| Job::Act { player: player.into(), action: MediaAction::Seek, value: Some(at) };
        let pause = |player: &str| Job::Act { player: player.into(), action: MediaAction::Pause, value: None };
        let acts = acts_of(vec![seek("a", 1.0), seek("b", 2.0), pause("a"), seek("a", 3.0), Job::Read]);
        let summary: Vec<(&str, MediaAction, Option<f64>)> = acts.iter().map(|(p, a, x)| (p.as_str(), *a, *x)).collect();
        assert_eq!(summary, [("b", MediaAction::Seek, Some(2.0)), ("a", MediaAction::Pause, None), ("a", MediaAction::Seek, Some(3.0))]);
    }

    #[test]
    fn a_panicking_job_costs_one_reading_and_a_batch_report_frees_every_job() {
        assert_eq!(guarded(|| 7), Some(7));
        assert_eq!(guarded(|| -> u8 { panic!("boom") }), None);
        let (mut np, _queue) = runtime();
        let mut state = State::new();
        np.watch(Some(1), true, &mut state).unwrap();
        np.pending = 3;
        np.finish(&mut state, NowPlayingReport { players: None, at_ms: 5, jobs: 3 });
        assert_eq!(np.pending, 0);
        assert!(state.now_playing.players.is_empty(), "a failed reading changes nothing");
    }

    #[test]
    fn players_follow_the_channel_their_app_is_routed_to() {
        use model::{Command, apply};

        let (mut np, _queue) = runtime();
        let mut state = State::new();
        apply(&mut state, Command::AddChannel { name: "Browser".into() }).unwrap();
        let channel = state.channels.last().unwrap().id.clone();
        np.watch(Some(1), true, &mut state).unwrap();
        np.finish(&mut state, report(vec![model_player(info("a", "x", None))], 1));
        assert_eq!(state.now_playing.players[0].channel, None);
        let command = Command::SetOverride { bundle_id: "x".into(), app_name: "X".into(), channel: Some(channel.clone()) };
        apply(&mut state, command).unwrap();
        np.relink(&mut state);
        assert_eq!(state.now_playing.players[0].channel, Some(channel));
    }

    #[test]
    fn an_action_is_followed_by_a_reading() {
        let (mut np, queue) = runtime();
        np.act("a".into(), MediaAction::Pause, None);
        assert!(matches!(queue.try_recv(), Ok(Job::Act { action: MediaAction::Pause, .. })));
        assert_eq!(np.pending, 1);
    }
}
