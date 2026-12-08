import { Icon } from "../../shared/ui/Icon.tsx";
import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";
import { Fader } from "../../shared/ui/Fader.tsx";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { IconButton } from "../../shared/ui/IconButton.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { volumePercent, type Player, type State } from "@app/client";
import { formatClock } from "../../shared/format.ts";
import {
  allowCommand,
  artworkSrc,
  canPlayPause,
  channelSend,
  currentPosition,
  hintText,
  isPlaying,
  mutedCommand,
  needsAccess,
  playPauseCommand,
  playerLabel,
  playerLines,
  sectionPlayers,
  progressOf,
  progressText,
  RATES,
  rateCommand,
  rateLabel,
  seekCommand,
  setSendMuteCommand,
  setSendVolumeCommand,
  SKIP_SECONDS,
  skipByCommand,
  skipCommand,
  volumeCommand,
  watchCommand,
  type PlayerGroup,
} from "./nowPlayingLogic.ts";
import { ICON_XL } from "../../shared/sizes.ts";
import { mediaIsPaused, pauseAllLabel } from "../talk/mediaLogic.ts";
import { usePauseMedia } from "../talk/PauseMedia.tsx";
import { Alert } from "../../shared/ui/Alert.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";

function useWatch(): void {
  const { online, send } = useCore();
  const sendRef = useRef(send);
  sendRef.current = send;
  const [visible, setVisible] = useState(() => document.visibilityState !== "hidden");
  useEffect(() => {
    const onChange = (): void => setVisible(document.visibilityState !== "hidden");
    document.addEventListener("visibilitychange", onChange);
    return () => document.removeEventListener("visibilitychange", onChange);
  }, []);
  // The watch belongs to the connection, so a reconnect (online turning true again) asks again.
  useEffect(() => {
    if (!online || !visible) return;
    void sendRef.current(watchCommand(true));
    return () => {
      void sendRef.current(watchCommand(false));
    };
  }, [online, visible]);
}

function useNow(active: boolean): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 250);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

/** When this browser first saw the reading `updatedAt` stands for. Progress runs from this time, not from the Mac's clock. */
function useReceivedAt(updatedAt: number): number {
  const seen = useRef({ updatedAt: -1, at: 0 });
  if (seen.current.updatedAt !== updatedAt) seen.current = { updatedAt, at: Date.now() };
  return seen.current.at;
}

type BarStyle = CSSProperties & { "--p": string };

const percentOf = (fraction: number): string => `${fraction * 100}%`;

interface SeekProps {
  player: Player;
  updatedAt: number;
  receivedAt: number;
  now: number;
}

function Seek({ player, updatedAt, receivedAt, now }: SeekProps): ReactNode {
  const { online, send } = useCore();
  const duration = player.duration;
  // What the user asked for stays on screen until the core reports it, or for 2 s.
  const [pending, setPending] = useState<{ position: number; updatedAt: number } | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => setPending(null), 2000);
    return () => clearTimeout(timer);
  }, [pending]);
  if (duration === null) return <span className="np-time">{formatClock(currentPosition(player, receivedAt, now))}</span>;

  const moved = pending && pending.updatedAt === updatedAt ? pending.position : currentPosition(player, receivedAt, now);
  const shown = dragging ?? moved;
  const commit = (): void => {
    if (dragging === null) return;
    setPending({ position: dragging, updatedAt });
    void send(seekCommand(player, dragging));
    setDragging(null);
  };
  const style: BarStyle = { "--p": percentOf(progressOf(shown, duration) ?? 0) };
  return (
    <div className="np-progress">
      <span className="np-time" aria-hidden="true">
        {formatClock(shown)}
      </span>
      <input
        type="range"
        className="g-slider"
        min={0}
        max={duration}
        step={1}
        value={shown}
        disabled={!online || !player.capabilities.seek}
        aria-label={`Position of ${playerLabel(player)}`}
        aria-valuetext={progressText(shown, duration)}
        style={style}
        onChange={(e) => setDragging(Number(e.target.value))}
        onPointerUp={commit}
        onKeyUp={commit}
        onBlur={commit}
      />
      <span className="np-time" aria-hidden="true">
        {formatClock(duration)}
      </span>
    </div>
  );
}

interface TabVolumeProps {
  player: Player;
  updatedAt: number;
  route: string;
}

function TabVolume({ player, updatedAt, route }: TabVolumeProps): ReactNode {
  const { online, send } = useCore();
  const [pending, setPending] = useState<{ volume?: number; muted?: boolean; updatedAt: number } | null>(null);
  const [dragging, setDragging] = useState<number | null>(null);
  useEffect(() => {
    if (!pending) return;
    const timer = setTimeout(() => setPending(null), 2000);
    return () => clearTimeout(timer);
  }, [pending]);

  const fresh = pending && pending.updatedAt === updatedAt ? pending : null;
  const volume = dragging ?? fresh?.volume ?? player.volume ?? 1;
  const muted = fresh?.muted ?? player.muted ?? false;
  const name = playerLabel(player);
  const commit = (): void => {
    if (dragging === null) return;
    setPending({ ...fresh, volume: dragging, updatedAt });
    void send(volumeCommand(player, dragging));
    setDragging(null);
  };
  const style: BarStyle = { "--p": percentOf(volume) };
  return (
    <div className="np-volume">
      {player.capabilities.mute && (
        <IconButton
          icon={muted ? "volume_off" : "volume_up"}
          label={`Mute ${name}`}
          pressed={muted}
          disabled={!online}
          onClick={() => {
            setPending({ ...fresh, muted: !muted, updatedAt });
            void send(mutedCommand(player, !muted));
          }}
        />
      )}
      {player.capabilities.volume && (
        <>
          <input
            type="range"
            className="g-slider"
            min={0}
            max={1}
            step={0.01}
            value={volume}
            disabled={!online}
            aria-label={`Volume of ${name}`}
            aria-valuetext={`${volumePercent(volume)}%`}
            style={style}
            onChange={(e) => setDragging(Number(e.target.value))}
            onPointerUp={commit}
            onKeyUp={commit}
            onBlur={commit}
          />
          <span className="caption" aria-hidden="true">
            {volumePercent(volume)}%
          </span>
        </>
      )}
      <span className="caption np-route">{route}</span>
    </div>
  );
}

function PlayerMenu({ player }: { player: Player }): ReactNode {
  const { online, send } = useCore();
  const items: MenuItem[] = [];
  if (player.capabilities.rate) {
    for (const rate of RATES) {
      items.push({ label: `Speed ${rateLabel(rate)}`, icon: rate === player.rate ? "check" : undefined, onSelect: () => void send(rateCommand(player, rate)) });
    }
  }
  if (player.capabilities.seek) {
    if (items.length > 0) items.push({ kind: "separator" });
    items.push({ label: "Restart", icon: "replay", onSelect: () => void send(seekCommand(player, 0)) });
  }
  if (items.length === 0) return null;
  return <Menu label={`Playback options for ${playerLabel(player)}`} icon={"speed"} items={items} disabled={!online} className="np-menu" />;
}

function Artwork({ player, version }: { player: Player; version: string | null }): ReactNode {
  const src = artworkSrc(player.artworkUrl);
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [src]);
  return (
    <span className="np-art" aria-hidden="true">
      {src !== null && !failed ? (
        <img src={src} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer" draggable={false} onError={() => setFailed(true)} />
      ) : (
        <AppIcon bundleId={player.bundleId} version={version} size={20} />
      )}
    </span>
  );
}

interface CardProps {
  player: Player;
  updatedAt: number;
  receivedAt: number;
  now: number;
  version: string | null;
  route: string;
}

function PlayerCard({ player, updatedAt, receivedAt, now, version, route }: CardProps): ReactNode {
  const { online, send } = useCore();
  const lines = playerLines(player);
  const playing = isPlaying(player);
  const name = playerLabel(player);
  const caps = player.capabilities;
  const controls = caps.play || caps.pause || caps.next || caps.previous || caps.skip;
  return (
    <li className="np-card" data-state={player.state}>
      <div className="np-head">
        <Artwork player={player} version={version} />
        <div className="np-text">
          <div className="np-caption">{player.host === null ? player.appName : `${player.appName} · ${player.host}`}</div>
          <p className="np-title" title={lines.primary ?? undefined}>
            {lines.primary ?? <span className="np-quiet">Making sound</span>}
          </p>
          {lines.secondary !== null && (
            <p className="np-sub" title={lines.secondary}>
              {lines.secondary}
            </p>
          )}
        </div>
        <Badge tone={playing ? "success" : "neutral"} dot={playing}>
          {playing ? "Playing" : "Paused"}
        </Badge>
      </div>
      {player.source !== "app" && <Seek player={player} updatedAt={updatedAt} receivedAt={receivedAt} now={now} />}
      {controls && (
        <div className="np-controls">
          <div role="group" aria-label={`Playback of ${name}`} className="g-group">
            {caps.previous && (
              <IconButton icon={"skip_previous"} label={`Previous track in ${player.appName}`} disabled={!online} onClick={() => void send(skipCommand(player, "previous"))} />
            )}
            {caps.skip && (
              <IconButton icon={"replay_10"} label={`Back ${SKIP_SECONDS} seconds in ${name}`} disabled={!online} onClick={() => void send(skipByCommand(player, -SKIP_SECONDS))} />
            )}
            <IconButton
              icon={playing ? "pause" : "play_arrow"}
              label={`${playing ? "Pause" : "Play"} ${name}`}
              variant="primary"
              disabled={!online || !canPlayPause(player)}
              onClick={() => void send(playPauseCommand(player))}
            />
            {caps.skip && (
              <IconButton icon={"forward_10"} label={`Forward ${SKIP_SECONDS} seconds in ${name}`} disabled={!online} onClick={() => void send(skipByCommand(player, SKIP_SECONDS))} />
            )}
            {caps.next && (
              <IconButton icon={"skip_next"} label={`Next track in ${player.appName}`} disabled={!online} onClick={() => void send(skipCommand(player, "next"))} />
            )}
          </div>
          <PlayerMenu player={player} />
        </div>
      )}
      <TabVolume player={player} updatedAt={updatedAt} route={route} />
    </li>
  );
}

function ChannelControls({ state, player }: { state: State; player: Pick<Player, "channel"> }): ReactNode {
  const { online, send, meters } = useCore();
  const found = channelSend(state, player);
  if (found === null) return <span className="caption">Plays through System</span>;
  const { channel, volume, muted } = found;
  return (
    <div className="np-channel">
      <span className="caption np-route">{channel.name}</span>
      <Fader
        label={`${channel.name} volume`}
        value={volume}
        muted={muted}
        disabled={!online}
        vertical={false}
        onChange={(v) => void send(setSendVolumeCommand(channel.id, v))}
      />
      <span className="caption" aria-hidden="true">
        {volumePercent(volume)}%
      </span>
      <IconButton
        icon={muted ? "volume_off" : "volume_up"}
        label={`Mute ${channel.name}`}
        pressed={muted}
        disabled={!online}
        onClick={() => void send(setSendMuteCommand(channel.id, !muted))}
      />
      <Meter bus={meters} source={{ kind: "send", id: channel.id, mix: "personal" }} className="np-meter" />
    </div>
  );
}

export function PauseAllButton(): ReactNode {
  const { online } = useCore();
  const { media, toggle } = usePauseMedia();
  return (
    <Button icon={mediaIsPaused(media) ? "play_arrow" : "pause"} disabled={!online} onClick={toggle}>
      {pauseAllLabel(media)}
    </Button>
  );
}

export function NowPlayingView(): ReactNode {
  const { state, online, send } = useCore();
  useWatch();
  const { players, updatedAt } = state.nowPlaying;
  const receivedAt = useReceivedAt(updatedAt);
  const now = useNow(players.some(isPlaying));
  const { groups, soundOnly, hints } = sectionPlayers(players);
  const versionOf = (bundleId: string): string | null => state.runningApps.find((a) => a.bundleId === bundleId)?.iconVersion ?? null;
  const routeOf = (player: Pick<Player, "channel">): string => channelSend(state, player)?.channel.name ?? "System";

  if (players.length === 0) {
    return (
      <div className="g-empty-state np-empty" role="status">
        <span className="g-empty-icon" aria-hidden="true">
          <Icon name="music_note" size={ICON_XL / 2} />
        </span>
        <p className="g-empty-title">Nothing is playing</p>
        <p className="g-empty-desc">Music, Spotify, browser tabs and other apps that make sound show up here.</p>
      </div>
    );
  }

  return (
    <div className="nowplaying">
      {hints.map((player) => (
        <Alert
          key={player.id}
          tone="warning"
          title={player.appName}
          action={
            needsAccess(player) && (
              <Button size="sm" variant="primary" icon="verified_user" disabled={!online} onClick={() => void send(allowCommand(player))}>
                Allow access
              </Button>
            )
          }
        >
          {hintText(player)}
        </Alert>
      ))}

      {groups.map((group: PlayerGroup) => {
        const version = versionOf(group.bundleId);
        return (
          <section key={group.bundleId} className="np-group" aria-label={group.appName}>
            <div className="np-group-head">
              <span className="np-app">
                <AppIcon bundleId={group.bundleId} version={version} size={20} />
                <h3 className="g-h3">{group.appName}</h3>
              </span>
              <ChannelControls state={state} player={group} />
            </div>
            <ul className="np-cards">
              {group.players.map((player) => (
                <PlayerCard key={player.id} player={player} updatedAt={updatedAt} receivedAt={receivedAt} now={now} version={version} route={routeOf(player)} />
              ))}
            </ul>
          </section>
        );
      })}

      {soundOnly.length > 0 && (
        <section className="np-group" aria-label="Apps making sound">
          <div className="np-group-head">
            <h3 className="g-h3">Apps making sound</h3>
            <span className="caption">Not media players</span>
          </div>
          <ul className="np-apps">
            {soundOnly.map((player) => (
              <li key={player.id} className="np-app-row">
                <span className="np-app">
                  <AppIcon bundleId={player.bundleId} version={versionOf(player.bundleId)} size={20} />
                  <span className="np-app-name">{player.appName}</span>
                </span>
                <ChannelControls state={state} player={player} />
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}
