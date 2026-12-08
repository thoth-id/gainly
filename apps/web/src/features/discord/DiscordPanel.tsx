import { useId, useState, type FormEvent, type ReactNode } from "react";
import type { DiscordDevice } from "@app/client";
import { useCore } from "../../core/core.tsx";
import { useAnnounce } from "../../shared/announce.tsx";
import { ICON_MD } from "../../shared/sizes.ts";
import { Alert } from "../../shared/ui/Alert.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { Switch } from "../../shared/ui/Switch.tsx";
import { DISCORD_DEVELOPERS_URL, STATUS_LABEL, STATUS_TONE, canConnect, canSaveApp, connectLabel, statusNote, usesVirtualChat, virtualChat } from "./discordLogic.ts";

function AppForm(): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const ids = { client: useId(), secret: useId(), hint: useId() };
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const { configured } = state.discord;

  const save = async (event: FormEvent): Promise<void> => {
    event.preventDefault();
    const result = await send({ type: "setDiscordApp", clientId: clientId.trim(), clientSecret: clientSecret.trim() });
    if (!result.ok) return;
    setClientId("");
    setClientSecret("");
    announce("Discord application saved");
  };
  const remove = async (): Promise<void> => {
    const result = await send({ type: "setDiscordApp", clientId: "", clientSecret: "" });
    if (result.ok) announce("Discord application removed");
  };

  return (
    <section className="discord-block" aria-labelledby={ids.hint}>
      <h3 className="g-h3" id={ids.hint}>
        Application
      </h3>
      <ol className="discord-steps">
        <li>
          Create an application at{" "}
          <a className="g-link" href={DISCORD_DEVELOPERS_URL} target="_blank" rel="noreferrer">
            discord.com/developers/applications
          </a>
          .
        </li>
        <li>Under App Testers, add your own Discord account.</li>
        <li>
          Under OAuth2, add the redirect <code className="g-code">http://localhost</code>.
        </li>
        <li>Copy the Client ID and the Client Secret into the fields below.</li>
      </ol>
      <form className="discord-form" onSubmit={(e) => void save(e)}>
        <div className="g-field">
          <label className="g-label" htmlFor={ids.client}>
            Client ID
          </label>
          <input id={ids.client} className="g-input" inputMode="numeric" autoComplete="off" spellCheck={false} placeholder={configured ? "Saved" : ""} value={clientId} onChange={(e) => setClientId(e.target.value)} />
        </div>
        <div className="g-field">
          <label className="g-label" htmlFor={ids.secret}>
            Client Secret
          </label>
          <input
            id={ids.secret}
            className="g-input"
            type="password"
            autoComplete="new-password"
            spellCheck={false}
            placeholder={configured ? "Saved" : ""}
            value={clientSecret}
            onChange={(e) => setClientSecret(e.target.value)}
          />
          <span className="g-hint">Stored on this Mac, readable only by you. It is never shown again.</span>
        </div>
        <div className="discord-actions">
          <Button type="submit" variant="primary" size="sm" icon="check" disabled={!online || !canSaveApp(clientId, clientSecret)}>
            {configured ? "Replace" : "Save"}
          </Button>
          {configured && (
            <>
              <Badge tone="success">Saved</Badge>
              <Button size="sm" icon="delete" disabled={!online} onClick={() => void remove()}>
                Remove
              </Button>
            </>
          )}
        </div>
      </form>
    </section>
  );
}

function DeviceSelect({ label, devices, value, onPick }: { label: string; devices: DiscordDevice[]; value: string | null; onPick: (id: string) => void }): ReactNode {
  const id = useId();
  const { online } = useCore();
  return (
    <div className="g-field">
      <label className="g-label" htmlFor={id}>
        {label}
      </label>
      <div className="g-native">
        <select id={id} className="g-input g-native-select" disabled={!online || devices.length === 0} value={value ?? ""} onChange={(e) => onPick(e.target.value)}>
          {value === null && (
            <option value="" disabled>
              Not set
            </option>
          )}
          {devices.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
        <Icon name="keyboard_arrow_down" className="g-native-icon" />
      </div>
    </div>
  );
}

function Voice(): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const { discord } = state;
  const chat = virtualChat(state.devices.own);
  const using = usesVirtualChat(discord, state.devices.own);

  return (
    <>
      <DeviceSelect label="Discord input" devices={discord.inputDevices} value={discord.inputId} onPick={(input) => void send({ type: "setDiscordDevices", input })} />
      <div className="discord-actions">
        <Button
          size="sm"
          icon="headset_mic"
          disabled={!online || chat === null || using}
          onClick={() => {
            if (chat === null) return;
            void send({ type: "setDiscordDevices", input: chat.uid });
            announce(`Discord input set to ${chat.name}`);
          }}
        >
          {chat === null ? "Use Virtual Chat" : `Use ${chat.name}`}
        </Button>
        {using && <span className="caption">Discord already uses it</span>}
      </div>
      <DeviceSelect label="Discord output" devices={discord.outputDevices} value={discord.outputId} onPick={(output) => void send({ type: "setDiscordDevices", output })} />
      <div className="discord-switches">
        <Switch
          label="Mute in Discord"
          checked={discord.mute}
          disabled={!online}
          onChange={(muted) => {
            void send({ type: "setDiscordMute", muted });
            announce(muted ? "Discord muted" : "Discord unmuted");
          }}
        />
        <Switch
          label="Deafen in Discord"
          checked={discord.deaf}
          disabled={!online}
          onChange={(deafened) => {
            void send({ type: "setDiscordDeaf", deafened });
            announce(deafened ? "Discord deafened" : "Discord undeafened");
          }}
        />
      </div>
    </>
  );
}

function Connection(): ReactNode {
  const { online, send, state } = useCore();
  const announce = useAnnounce();
  const { discord } = state;
  const titleId = useId();
  const note = statusNote(discord);
  const [asking, setAsking] = useState(false);

  const connect = async (): Promise<void> => {
    setAsking(true);
    const result = await send({ type: "connectDiscord" });
    setAsking(false);
    announce(result.ok ? "Discord connection requested" : "Could not connect to Discord");
  };

  return (
    <section className="discord-block" aria-labelledby={titleId}>
      <h3 className="g-h3" id={titleId}>
        {discord.status === "connected" ? "Voice" : "Connection"}
      </h3>
      {discord.status === "connected" ? (
        <Voice />
      ) : (
        <>
          {note !== null && (
            <Alert tone={discord.status === "error" ? "danger" : discord.status === "needsAuthorization" ? "warning" : "neutral"} live={false}>
              {note}
            </Alert>
          )}
          {canConnect(discord) && (
            <>
              <div className="discord-actions">
                <Button variant="primary" size="sm" icon="power" disabled={!online || asking} onClick={() => void connect()}>
                  {connectLabel(discord.status)}
                </Button>
              </div>
              <p className="discord-note">Discord shows a prompt asking you to allow this app. Accept it in the Discord window; it only appears the first time.</p>
            </>
          )}
        </>
      )}
    </section>
  );
}

export function DiscordPanel(): ReactNode {
  const { state } = useCore();
  const titleId = useId();
  const { status } = state.discord;
  return (
    <section className="frame discord" aria-labelledby={titleId}>
      <div className="discord-head">
        <Icon name="headset_mic" size={ICON_MD} />
        <h2 className="g-h3" id={titleId}>
          Discord
        </h2>
        <Badge tone={STATUS_TONE[status]} dot>
          {STATUS_LABEL[status]}
        </Badge>
      </div>
      <div className="discord-body">
        <AppForm />
        <Connection />
      </div>
    </section>
  );
}
