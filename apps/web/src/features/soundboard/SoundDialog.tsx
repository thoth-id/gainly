import { useId, useRef, useState, type ChangeEvent, type CSSProperties, type FormEvent, type ReactNode } from "react";
import { useAnnounce } from "../../shared/announce.tsx";
import { useCore } from "../../core/core.tsx";
import { volumePercent, type Sound, type SoundMode } from "@app/client";
import {
  EMOJI_CHOICES,
  MAX_CATEGORY,
  MAX_SOUND_NAME,
  MODE_HINT,
  MODE_LABEL,
  SOUND_FORMATS,
  SOUND_LIMITS,
  SOUND_MODES,
  emojiProblem,
  soundFileProblem,
  soundLabel,
  uploadSound,
} from "./soundLogic.ts";
import { formatBytes } from "../../shared/format.ts";
import { useFileDrop } from "../../shared/hooks/useFileDrop.ts";
import { Dialog } from "../../shared/ui/Dialog.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";

interface SoundChanges {
  name?: string;
  emoji?: string;
  category?: string;
  volume?: number;
  mode?: SoundMode;
}

interface SoundDialogProps {
  sound: Sound | null;
  categories: readonly string[];
  onClose: () => void;
}

type RangeStyle = CSSProperties & { "--p": string };

const BLANK = { emoji: "", category: "", volume: 1, mode: "play" as SoundMode };

export function SoundDialog({ sound, categories, onClose }: SoundDialogProps): ReactNode {
  const { send } = useCore();
  const announce = useAnnounce();
  const [file, setFile] = useState<File | null>(null);
  const [fileProblem, setFileProblem] = useState<string | null>(null);
  const [name, setName] = useState(sound?.name ?? "");
  const [emoji, setEmoji] = useState(sound?.emoji ?? BLANK.emoji);
  const [category, setCategory] = useState(sound?.category ?? BLANK.category);
  const [volume, setVolume] = useState(sound?.volume ?? BLANK.volume);
  const [mode, setMode] = useState<SoundMode>(sound?.mode ?? BLANK.mode);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const picker = useRef<HTMLInputElement>(null);
  const formId = useId();
  const ids = { emoji: useId(), emojiError: useId(), categories: useId(), name: useId(), category: useId(), volume: useId() };
  const problem = emojiProblem(emoji);
  const valid = name.trim() !== "" && problem === null && (sound !== null || (file !== null && fileProblem === null));

  const choose = (picked: File | undefined): void => {
    if (!picked) return;
    const found = soundFileProblem(picked);
    setFileProblem(found);
    setFailure(null);
    setFile(found === null ? picked : null);
    if (found === null && name.trim() === "") setName(soundLabel(picked.name));
  };

  const onPick = (e: ChangeEvent<HTMLInputElement>): void => {
    const picked = e.target.files?.[0];
    e.target.value = "";
    choose(picked);
  };

  const drop = useFileDrop({ stopPropagation: true, onFiles: (files) => choose(files[0]) });

  const changesFrom = (base: Sound): SoundChanges => {
    const changes: SoundChanges = {};
    if (name.trim() !== base.name) changes.name = name.trim();
    if (emoji.trim() !== (base.emoji ?? "")) changes.emoji = emoji.trim();
    if (category.trim() !== (base.category ?? "")) changes.category = category.trim();
    if (volume !== base.volume) changes.volume = volume;
    if (mode !== base.mode) changes.mode = mode;
    return changes;
  };

  const submit = async (e: FormEvent<HTMLFormElement>): Promise<void> => {
    e.preventDefault();
    if (!valid || busy) return;
    if (sound) {
      const changes = changesFrom(sound);
      if (Object.keys(changes).length > 0) void send({ type: "updateSound", sound: sound.id, ...changes });
      onClose();
      return;
    }
    if (!file) return;
    setBusy(true);
    const result = await uploadSound(file, name.trim());
    if ("error" in result) {
      setBusy(false);
      setFailure(result.error);
      return;
    }
    const changes = changesFrom(result.sound);
    if (Object.keys(changes).length > 0) void send({ type: "updateSound", sound: result.sound.id, ...changes });
    announce(`Added ${name.trim()}`);
    onClose();
  };

  const rangeStyle: RangeStyle = { "--p": `${volume * 100}%` };

  return (
    <Dialog
      title={sound ? `Edit ${sound.name}` : "Add sound"}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary" disabled={!valid || busy}>
            {sound ? "Save" : busy ? "Adding..." : "Add sound"}
          </Button>
        </>
      }
    >
      <form id={formId} className="sound-form" onSubmit={(e) => void submit(e)} method="dialog">
        <p className="sound-dialog-desc">{sound ? "Volume and mode apply from the next press." : `${SOUND_FORMATS}. ${SOUND_LIMITS}`}</p>

        {!sound && (
          <div className="g-field">
            <div
              className={`g-drop${drop.over ? " is-over" : ""}`}
              {...drop.props}
            >
              <input ref={picker} type="file" accept="audio/*,.wav,.aiff,.aif,.mp3,.m4a,.aac,.caf" hidden onChange={onPick} />
              <Icon name="upload" size={24} />
              {file ? (
                <span className="sound-file">
                  {file.name} · {formatBytes(file.size)}
                </span>
              ) : (
                <span>Drop a file here</span>
              )}
              <Button size="sm" onClick={() => picker.current?.click()}>
                {file ? "Choose another file" : "Choose file"}
              </Button>
            </div>
            {fileProblem && (
              <div className="g-error" role="alert">
                {fileProblem}
              </div>
            )}
          </div>
        )}

        <div className="g-field">
          <label className="g-label" htmlFor={ids.name}>
            Name
          </label>
          <input id={ids.name} className="g-input" autoFocus required maxLength={MAX_SOUND_NAME} value={name} onChange={(e) => setName(e.target.value)} />
        </div>

        <div className="g-field">
          <label className="g-label" htmlFor={ids.emoji}>
            Emoji
          </label>
          <input
            id={ids.emoji}
            className="g-input emoji-input"
            value={emoji}
            placeholder="None"
            autoComplete="off"
            aria-invalid={problem !== null}
            aria-describedby={problem ? ids.emojiError : undefined}
            onChange={(e) => setEmoji(e.target.value)}
          />
          {problem && (
            <div id={ids.emojiError} className="g-error">
              {problem}
            </div>
          )}
          <div className="emoji-grid" role="group" aria-label="Pick an emoji">
            {EMOJI_CHOICES.map((choice) => (
              <button key={choice} type="button" className="emoji-choice" aria-pressed={emoji.trim() === choice} aria-label={choice} onClick={() => setEmoji(choice)}>
                {choice}
              </button>
            ))}
          </div>
          <Button size="sm" className="emoji-clear" disabled={emoji === ""} onClick={() => setEmoji("")}>
            No emoji
          </Button>
        </div>

        <div className="g-field">
          <label className="g-label" htmlFor={ids.category}>
            Category
          </label>
          <input
            id={ids.category}
            className="g-input"
            list={ids.categories}
            maxLength={MAX_CATEGORY}
            placeholder="No category"
            value={category}
            onChange={(e) => setCategory(e.target.value)}
          />
          <datalist id={ids.categories}>
            {categories.map((c) => (
              <option key={c} value={c} />
            ))}
          </datalist>
        </div>

        <div className="g-field">
          <div className="g-slider-head">
            <label className="g-label" htmlFor={ids.volume}>
              Volume
            </label>
            <output className="g-slider-val" htmlFor={ids.volume}>
              {volumePercent(volume)}%
            </output>
          </div>
          <input
            id={ids.volume}
            className="g-slider"
            type="range"
            min={0}
            max={1}
            step={0.01}
            value={volume}
            style={rangeStyle}
            onChange={(e) => setVolume(Number(e.target.value))}
          />
        </div>

        <div className="g-field">
          <span className="g-label">When pressed while playing</span>
          <SegmentedControl label="When pressed while playing" items={SOUND_MODES.map((m) => ({ value: m, label: MODE_LABEL[m] }))} value={mode} onChange={setMode} />
          <div className="g-hint">{MODE_HINT[mode]}</div>
        </div>

        {failure && (
          <div className="g-error" role="alert">
            {failure}
          </div>
        )}
      </form>
    </Dialog>
  );
}
