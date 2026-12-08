import { Icon } from "../../shared/ui/Icon.tsx";
import { useEffect, useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import type { MeterBus } from "../../core/meterBus.ts";
import { volumePercent, type Sound } from "@app/client";
import {
  MODE_HINT,
  MODE_LABEL,
  SOUND_FORMATS,
  categoriesOf,
  gridMove,
  groupKey,
  groupSounds,
  loadCollapsed,
  moveTarget,
  saveCollapsed,
  soundFileProblem,
  uploadSound,
  type GridKey,
} from "./soundLogic.ts";
import { formatDuration, plural } from "../../shared/format.ts";
import { useFileDrop } from "../../shared/hooks/useFileDrop.ts";
import { reorderMenuItems } from "../../shared/reorderLogic.ts";
import { shortcutAttr } from "../index.ts";
import { useShortcut } from "../../shared/hooks/useShortcuts.ts";
import { ConfirmDialog } from "../../shared/ui/Dialog.tsx";
import { useRowMenu } from "../../shared/devMode.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { SoundDialog } from "./SoundDialog.tsx";
import { ICON_XL } from "../../shared/sizes.ts";
import { Alert } from "../../shared/ui/Alert.tsx";
import { Badge } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Fader } from "../../shared/ui/Fader.tsx";
import { IconButton } from "../../shared/ui/IconButton.tsx";
import { Meter } from "../../shared/ui/Meter.tsx";

const GRID_KEYS: readonly string[] = ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Home", "End"];

const SOUNDBOARD = "soundboard";

interface Upload {
  id: number;
  name: string;
  problem: string | null;
}

export function SoundboardActions(): ReactNode {
  const { state, online, send } = useCore();
  const announce = useAnnounce();
  const [adding, setAdding] = useState(false);
  const stopAll = (): void => {
    void send({ type: "stopAllSounds" });
    announce("Stopped all sounds");
  };
  useShortcut("stopSounds", stopAll);
  return (
    <>
      <Button icon="stop" disabled={!online} aria-keyshortcuts={shortcutAttr("stopSounds")} title="Stop all sounds (.)" onClick={stopAll}>
        Stop all
      </Button>
      <Button variant="primary" icon="add" disabled={!online} onClick={() => setAdding(true)}>
        Add sound
      </Button>
      {adding && <SoundDialog sound={null} categories={categoriesOf(state.sounds)} onClose={() => setAdding(false)} />}
    </>
  );
}

interface PadProps {
  sound: Sound;
  playing: boolean;
  selected: boolean;
  tabbable: boolean;
  meters: MeterBus;
  online: boolean;
  menu: MenuItem[];
  onPlay: () => void;
  onSelect: () => void;
}

function SoundPad({ sound, playing, selected, tabbable, meters, online, menu, onPlay, onSelect }: PadProps): ReactNode {
  const bar = useRef<HTMLDivElement>(null);
  const context = useRowMenu(sound.name, menu, sound.id);
  useEffect(() => {
    if (!playing) return;
    return meters.subscribe({ kind: "sound", id: sound.id }, (progress) => bar.current?.style.setProperty("width", `${progress * 100}%`));
  }, [playing, meters, sound.id]);

  return (
    <li className="sound-item" {...context.props}>
      <button
        type="button"
        className="sound-pad"
        data-sound-play
        data-sound-id={sound.id}
        data-selected={selected}
        tabIndex={tabbable ? 0 : -1}
        disabled={!online}
        onFocus={onSelect}
        onClick={onPlay}
      >
        <span className="row-between">
          <span className="sound-emoji" aria-hidden="true">
            {sound.emoji ?? <Icon name="graphic_eq" />}
          </span>
          {playing && (
            <Badge tone="success" dot>
              Playing
            </Badge>
          )}
          <span className="sound-dur">{formatDuration(sound.durationMs)}</span>
        </span>
        <span className="sound-name">{sound.name}</span>
        {playing && (
          <span className="g-progress g-progress--success sound-progress" aria-hidden="true">
            <span className="g-progress-bar" ref={bar} />
          </span>
        )}
      </button>
      {context.element}
    </li>
  );
}

interface DetailsProps {
  sound: Sound;
  online: boolean;
  menu: MenuItem[];
  onPlay: () => void;
}

function SoundDetails({ sound, online, menu, onPlay }: DetailsProps): ReactNode {
  return (
    <>
      <div className="sound-aside-head">
        <div className="sound-aside-title">
          <div className="caption">Selected sound</div>
          <h2 className="g-h2">
            {sound.emoji && (
              <span className="sound-aside-emoji" aria-hidden="true">
                {sound.emoji}{" "}
              </span>
            )}
            {sound.name}
          </h2>
        </div>
        <IconButton icon="play_arrow" label={`Play ${sound.name}`} disabled={!online} onClick={onPlay} />
        <Menu label={`More for ${sound.name}`} items={menu} disabled={!online} />
      </div>
      <dl className="sound-facts">
        <div className="sound-fact">
          <dt>Mode</dt>
          <dd>
            {MODE_LABEL[sound.mode]}
            <span className="sound-fact-note">{MODE_HINT[sound.mode]}</span>
          </dd>
        </div>
        <div className="sound-fact">
          <dt>Category</dt>
          <dd>{sound.category ?? <span className="sound-fact-note">No category</span>}</dd>
        </div>
        <div className="sound-fact">
          <dt>Volume</dt>
          <dd className="caption">{volumePercent(sound.volume)}%</dd>
        </div>
        <div className="sound-fact">
          <dt>Length</dt>
          <dd className="caption">{formatDuration(sound.durationMs)}</dd>
        </div>
        <div className="sound-fact">
          <dt>File</dt>
          <dd className="caption">{sound.file}</dd>
        </div>
      </dl>
    </>
  );
}

function Strip(): ReactNode {
  const { state, online, send, meters } = useCore();
  const channel = state.channels.find((c) => c.kind === SOUNDBOARD);
  if (!channel) return null;
  const personal = channel.sends.personal;
  const mixes = state.mixes.filter((m) => !m.hidden);
  return (
    <div className="sound-strip">
      <div className="sound-cell">
        <div className="sound-cell-head">
          <span className="sound-cell-title">Soundboard volume</span>
          <span className="caption">{volumePercent(personal.volume)}%</span>
        </div>
        <Fader
          label="Soundboard volume in Personal"
          value={personal.volume}
          muted={personal.muted}
          disabled={!online}
          vertical={false}
          onChange={(volume) => void send({ type: "setVolume", channel: SOUNDBOARD, mix: "personal", volume })}
        />
        <Meter bus={meters} source={{ kind: "send", id: SOUNDBOARD, mix: "personal" }} />
      </div>
      <div className="sound-cell">
        <span className="sound-cell-title">Plays into</span>
        <ul className="sound-mixes" aria-label="Mixes the soundboard plays into">
          {mixes.map((mix) => {
            const send = channel.sends[mix.id];
            const open = !send.muted && send.volume > 0;
            return (
              <li key={mix.id}>
                <Badge tone={open ? "success" : "neutral"} dot={open}>
                  {mix.name}
                  {open ? "" : " off"}
                </Badge>
              </li>
            );
          })}
        </ul>
        <span className="sound-cell-note">Set per mix in Audio.</span>
      </div>
    </div>
  );
}

export function SoundboardView(): ReactNode {
  const { state, online, send, meters } = useCore();
  const announce = useAnnounce();
  const { sounds } = state;
  const playing = useMemo(() => new Set(state.playing), [state.playing]);
  const groups = useMemo(() => groupSounds(sounds), [sounds]);
  const [collapsed, setCollapsed] = useState(loadCollapsed);
  const [active, setActive] = useState<string | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<string | null>(null);
  const [removing, setRemoving] = useState<string | null>(null);
  const [uploading, setUploading] = useState(0);
  const [problems, setProblems] = useState<Upload[]>([]);
  const grids = useRef<HTMLDivElement>(null);
  const nextUpload = useRef(1);
  const panelId = useId();
  const flat = groups.length === 1 && groups[0]?.category === null;

  useEffect(() => saveCollapsed(collapsed), [collapsed]);

  const visible = groups.filter((g) => flat || !collapsed.has(groupKey(g.category))).flatMap((g) => g.sounds);
  const tabbable = visible.some((s) => s.id === active) ? active : (visible[0]?.id ?? null);

  const addFiles = async (files: readonly File[]): Promise<void> => {
    if (files.length === 0) return;
    const found: Upload[] = [];
    let added = 0;
    setUploading((n) => n + files.length);
    for (const file of files) {
      let problem = soundFileProblem(file);
      if (problem === null) {
        const result = await uploadSound(file);
        if ("error" in result) problem = result.error;
      }
      if (problem) found.push({ id: nextUpload.current++, name: file.name, problem });
      else added += 1;
      setUploading((n) => n - 1);
    }
    if (found.length > 0) setProblems((list) => [...list, ...found]);
    announce(added > 0 ? `Added ${plural(added, "sound")}` : "No sounds were added");
  };

  const drop = useFileDrop({ enabled: online, onFiles: (files) => void addFiles(files) });

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>): void => {
    if (e.ctrlKey || e.metaKey || e.altKey || !GRID_KEYS.includes(e.key)) return;
    const target = e.target;
    if (!(target instanceof HTMLElement) || !target.matches("[data-sound-play]")) return;
    const tiles = [...(grids.current?.querySelectorAll<HTMLElement>("[data-sound-play]") ?? [])].filter((el) => !el.closest("[hidden]"));
    const next = gridMove(tiles.map((el) => el.getBoundingClientRect()), tiles.indexOf(target), e.key as GridKey);
    e.preventDefault();
    const el = next === null ? undefined : tiles[next];
    el?.focus();
    el?.scrollIntoView({ block: "nearest" });
  };

  const menuFor = (sound: Sound): MenuItem[] => {
    const earlier = moveTarget(sounds, sound.id, -1);
    const later = moveTarget(sounds, sound.id, 1);
    return [
      { label: "Edit", icon: "edit", onSelect: () => setEditing(sound.id) },
      ...reorderMenuItems(earlier, later, (index) => void send({ type: "moveSound", sound: sound.id, index }), "grid"),
      { kind: "separator" },
      { label: "Remove", icon: "delete", danger: true, onSelect: () => setRemoving(sound.id) },
    ];
  };

  const play = (sound: Sound): void => void send({ type: "playSound", sound: sound.id });

  const pad = (sound: Sound): ReactNode => (
    <SoundPad
      key={sound.id}
      sound={sound}
      playing={playing.has(sound.id)}
      selected={sound.id === selected}
      tabbable={sound.id === tabbable}
      meters={meters}
      online={online}
      menu={menuFor(sound)}
      onPlay={() => play(sound)}
      onSelect={() => {
        setActive(sound.id);
        setSelected(sound.id);
      }}
    />
  );

  const selectedSound = sounds.find((s) => s.id === selected);
  const editingSound = sounds.find((s) => s.id === editing);
  const removingSound = sounds.find((s) => s.id === removing);

  return (
    <>
      <section
        className="soundboard"
        data-dropping={drop.over}
        aria-label="Soundboard"
        {...drop.props}
      >
        <Strip />

        {uploading > 0 && (
          <div className="sound-notes">
            <Alert tone="info">
              Adding {plural(uploading, "sound")}...
            </Alert>
          </div>
        )}
        {problems.length > 0 && (
          <ul className="sound-notes" aria-label="Sounds that were not added">
            {problems.map((p) => (
              <li key={p.id}>
                <Alert
                  tone="danger"
                  action={<IconButton icon="close" variant="ghost" label={`Dismiss: ${p.problem}`} onClick={() => setProblems((list) => list.filter((x) => x.id !== p.id))} />}
                >
                  {p.problem}
                </Alert>
              </li>
            ))}
          </ul>
        )}

        {sounds.length === 0 ? (
          <div className="g-empty-state sound-empty">
            <span className="g-empty-icon" aria-hidden="true">
              <Icon name="graphic_eq" size={ICON_XL / 2} />
            </span>
            <p className="g-empty-title">No sounds yet</p>
            <p className="g-empty-desc">Add an audio file ({SOUND_FORMATS}), or drop files on this page.</p>
            <div className="g-empty-action">
              <Button variant="primary" icon="add" disabled={!online} onClick={() => setAdding(true)}>
                Add sound
              </Button>
            </div>
          </div>
        ) : (
          <div className="sound-layout">
            <div className="sound-groups" ref={grids} onKeyDown={onKeyDown}>
              {groups.map((group) => {
                const key = groupKey(group.category);
                const open = flat || !collapsed.has(key);
                const id = `${panelId}${key}`;
                return (
                  <section key={key} className="sound-group" aria-label={flat ? "Sounds" : undefined} aria-labelledby={flat ? undefined : `${id}-h`}>
                    {!flat && (
                      <h3 id={`${id}-h`} className="sound-group-title">
                        <button
                          type="button"
                          aria-expanded={open}
                          aria-controls={id}
                          onClick={() => setCollapsed((set) => (set.has(key) ? new Set([...set].filter((k) => k !== key)) : new Set(set).add(key)))}
                        >
                          <Icon name="keyboard_arrow_down" />
                          <span>{group.title}</span>
                          <span className="caption">
                            {group.sounds.length}
                            <span className="sr-only"> {group.sounds.length === 1 ? "sound" : "sounds"}</span>
                          </span>
                        </button>
                      </h3>
                    )}
                    <ul id={id} className="sound-grid" hidden={!open}>
                      {group.sounds.map(pad)}
                    </ul>
                  </section>
                );
              })}
            </div>

            <aside className="sound-aside" aria-label="Selected sound">
              {selectedSound ? (
                <SoundDetails sound={selectedSound} online={online} menu={menuFor(selectedSound)} onPlay={() => play(selectedSound)} />
              ) : (
                <div className="g-empty-state sound-aside-empty">
                  <p className="g-empty-title">No sound selected</p>
                  <p className="g-empty-desc">Click a pad to play it and see its details here.</p>
                </div>
              )}
            </aside>
          </div>
        )}
      </section>

      {adding && <SoundDialog sound={null} categories={categoriesOf(sounds)} onClose={() => setAdding(false)} />}
      {editingSound && <SoundDialog sound={editingSound} categories={categoriesOf(sounds)} onClose={() => setEditing(null)} />}
      {removingSound && (
        <ConfirmDialog
          title={`Remove ${removingSound.name}?`}
          message="The sound and its audio file are deleted."
          confirmLabel="Remove sound"
          onConfirm={() => void send({ type: "removeSound", sound: removingSound.id })}
          onClose={() => setRemoving(null)}
        />
      )}
    </>
  );
}
