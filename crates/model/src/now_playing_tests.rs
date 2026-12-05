use super::*;

fn player(id: &str, capabilities: PlayerCapabilities) -> Player {
    Player {
        id: id.to_string(),
        source: PlayerSource::Music,
        bundle_id: "com.apple.Music".to_string(),
        app_name: "Music".to_string(),
        title: Some("Song".to_string()),
        artist: None,
        album: None,
        host: None,
        artwork_url: None,
        state: PlayerState::Playing,
        position: 1.0,
        duration: Some(100.0),
        rate: 1.0,
        volume: None,
        muted: None,
        channel: None,
        capabilities,
        hint: None,
    }
}

fn all() -> PlayerCapabilities {
    PlayerCapabilities { play: true, pause: true, next: true, previous: true, seek: true, volume: true, mute: true, skip: true, rate: true }
}

fn state_with(players: Vec<Player>) -> State {
    let mut state = State::new();
    state.now_playing.players = players;
    state
}

fn control(player: &str, action: MediaAction, position: Option<f64>) -> Command {
    Command::MediaControl { player: player.to_string(), action, position, volume: None, muted: None, seconds: None, rate: None }
}

#[test]
fn media_control_needs_a_listed_player_that_can_do_it() {
    let mut state = state_with(vec![player("a", all()), player("b", PlayerCapabilities { pause: true, ..Default::default() })]);
    assert!(apply(&mut state, control("a", MediaAction::Next, None)).is_ok());
    assert!(apply(&mut state, control("b", MediaAction::Pause, None)).is_ok());
    assert_eq!(apply(&mut state, control("b", MediaAction::Next, None)).unwrap_err().to_string(), "this player cannot skip to the next track");
    assert_eq!(apply(&mut state, control("zzz", MediaAction::Pause, None)).unwrap_err().to_string(), "unknown player: zzz");
}

#[test]
fn seek_needs_a_position_of_zero_or_more() {
    let mut state = state_with(vec![player("a", all())]);
    assert!(apply(&mut state, control("a", MediaAction::Seek, Some(0.0))).is_ok());
    for bad in [None, Some(-1.0), Some(f64::NAN), Some(f64::INFINITY)] {
        assert!(apply(&mut state, control("a", MediaAction::Seek, bad)).is_err(), "{bad:?}");
    }
}

#[test]
fn the_other_controls_validate_their_own_value() {
    let mut state = state_with(vec![player("a", all()), player("b", PlayerCapabilities { pause: true, ..Default::default() })]);
    let with = |action, volume, muted, seconds, rate| Command::MediaControl { player: "a".into(), action, position: None, volume, muted, seconds, rate };
    assert!(apply(&mut state, with(MediaAction::SetVolume, Some(0.0), None, None, None)).is_ok());
    assert!(apply(&mut state, with(MediaAction::SetVolume, Some(1.0), None, None, None)).is_ok());
    for bad in [None, Some(-0.1), Some(1.1), Some(f64::NAN)] {
        assert!(apply(&mut state, with(MediaAction::SetVolume, bad, None, None, None)).is_err(), "{bad:?}");
    }
    assert!(apply(&mut state, with(MediaAction::SetMuted, None, Some(true), None, None)).is_ok());
    assert!(apply(&mut state, with(MediaAction::SetMuted, None, None, None, None)).is_err());
    assert!(apply(&mut state, with(MediaAction::Skip, None, None, Some(-10.0), None)).is_ok());
    for bad in [None, Some(f64::INFINITY), Some(7200.0)] {
        assert!(apply(&mut state, with(MediaAction::Skip, None, None, bad, None)).is_err(), "{bad:?}");
    }
    assert!(apply(&mut state, with(MediaAction::SetRate, None, None, None, Some(1.25))).is_ok());
    for bad in [None, Some(0.0), Some(8.0), Some(f64::NAN)] {
        assert!(apply(&mut state, with(MediaAction::SetRate, None, None, None, bad)).is_err(), "{bad:?}");
    }
    let refused = Command::MediaControl { player: "b".into(), action: MediaAction::SetVolume, position: None, volume: Some(0.5), muted: None, seconds: None, rate: None };
    assert_eq!(apply(&mut state, refused).unwrap_err().to_string(), "this player cannot change the volume");
}

#[test]
fn watching_changes_nothing_in_the_model() {
    let mut state = State::new();
    let before = state.clone();
    apply(&mut state, Command::WatchNowPlaying { enabled: true }).unwrap();
    assert_eq!(state, before);
}

#[test]
fn now_playing_is_not_stored() {
    let mut state = state_with(vec![player("a", all())]);
    state.now_playing.watching = true;
    let json = StateStore::snapshot(&state).unwrap();
    assert!(!json.contains("nowPlaying") && !json.contains("Song"));
}

#[test]
fn commands_use_camel_case_on_the_wire() {
    let command: Command = serde_json::from_str(r#"{"type":"mediaControl","player":"x","action":"seek","position":12.5}"#).unwrap();
    assert_eq!(command, control("x", MediaAction::Seek, Some(12.5)));
    let command: Command = serde_json::from_str(r#"{"type":"watchNowPlaying","enabled":true}"#).unwrap();
    assert_eq!(command, Command::WatchNowPlaying { enabled: true });
}

#[test]
fn allowing_access_needs_a_listed_app_that_was_not_asked_yet() {
    let mut asked = player("com.apple.Safari", PlayerCapabilities::default());
    asked.bundle_id = "com.apple.Safari".to_string();
    asked.hint = Some(PlayerHint::NotAsked);
    let mut denied = player("com.google.Chrome", PlayerCapabilities::default());
    denied.bundle_id = "com.google.Chrome".to_string();
    denied.hint = Some(PlayerHint::NotAllowed);
    let mut state = state_with(vec![asked, denied, player("com.apple.Music", all())]);
    let allow = |bundle_id: &str| Command::AllowMediaAccess { bundle_id: bundle_id.to_string() };
    assert!(apply(&mut state, allow("com.apple.Safari")).is_ok());
    for refused in ["com.google.Chrome", "com.apple.Music", "com.nobody"] {
        assert!(apply(&mut state, allow(refused)).is_err(), "{refused}");
    }
    let command: Command = serde_json::from_str(r#"{"type":"allowMediaAccess","bundleId":"com.apple.Safari"}"#).unwrap();
    assert_eq!(command, allow("com.apple.Safari"));
}
