use super::*;

fn app(id: &str, secret: &str) -> Command {
    Command::SetDiscordApp { client_id: id.to_string(), client_secret: secret.to_string() }
}

fn devices(input: Option<&str>, output: Option<&str>) -> Command {
    Command::SetDiscordDevices { input: input.map(str::to_string), output: output.map(str::to_string) }
}

#[test]
fn discord_commands_change_nothing_in_the_model() {
    let mut state = State::new();
    let before = state.clone();
    for command in [app("123", "secret"), app("", ""), Command::ConnectDiscord, devices(Some("a"), None), Command::SetDiscordMute { muted: true }, Command::SetDiscordDeaf { deafened: true }] {
        apply(&mut state, command).unwrap();
    }
    assert_eq!(state, before);
}

#[test]
fn an_application_needs_both_values_unless_it_is_cleared() {
    let mut state = State::new();
    assert!(apply(&mut state, app("123", "")).is_err());
    assert!(apply(&mut state, app("123", "   ")).is_err());
    assert!(apply(&mut state, app(&"1".repeat(300), "secret")).is_err());
    assert!(apply(&mut state, app("", "")).is_ok());
}

#[test]
fn devices_need_at_least_one_value() {
    let mut state = State::new();
    assert!(apply(&mut state, devices(None, None)).is_err());
    assert!(apply(&mut state, devices(Some(" "), Some(""))).is_err());
    assert!(apply(&mut state, devices(None, Some("Headphones"))).is_ok());
}

#[test]
fn commands_use_camel_case_on_the_wire() {
    let command: Command = serde_json::from_str(r#"{"type":"setDiscordApp","clientId":"1","clientSecret":"s"}"#).unwrap();
    assert_eq!(command, app("1", "s"));
    let command: Command = serde_json::from_str(r#"{"type":"setDiscordDevices","output":"Headphones"}"#).unwrap();
    assert_eq!(command, devices(None, Some("Headphones")));
    let command: Command = serde_json::from_str(r#"{"type":"setDiscordDeaf","deafened":true}"#).unwrap();
    assert_eq!(command, Command::SetDiscordDeaf { deafened: true });
    let command: Command = serde_json::from_str(r#"{"type":"connectDiscord"}"#).unwrap();
    assert_eq!(command, Command::ConnectDiscord);
}

#[test]
fn discord_is_not_stored() {
    let mut state = State::new();
    state.discord.configured = true;
    state.discord.status = DiscordStatus::Connected;
    let json = StateStore::snapshot(&state).unwrap();
    assert!(!json.contains("discord") && !json.contains("Discord"));
}

#[test]
fn the_state_serializes_the_status_in_camel_case() {
    let mut state = State::new();
    state.discord.status = DiscordStatus::NeedsAuthorization;
    let json = serde_json::to_value(&state).unwrap();
    assert_eq!(json["discord"]["status"], "needsAuthorization");
}
