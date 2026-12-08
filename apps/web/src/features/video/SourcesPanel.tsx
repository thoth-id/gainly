import { useEffect, useId, useRef, useState, type ChangeEvent, type ReactNode } from "react";
import { useCore } from "../../core/core.tsx";
import type { ImageInfo, NewSource, Scene, Source, SourceKindId, VideoState, WindowInfo } from "@app/client";
import {
  draftFromSettings,
  draftIsComplete,
  EMPTY_DRAFT,
  settingsFromDraft,
  SOURCE_ICON,
  SOURCE_KIND_LABEL,
  SOURCE_KINDS,
  sourceDetail,
  windowLabel,
  type SettingsDraft,
} from "./videoLogic.ts";
import { AppIcon } from "../../shared/ui/AppIcon.tsx";
import { postFile } from "../../shared/upload.ts";
import { Dialog, PromptDialog } from "../../shared/ui/Dialog.tsx";
import { Menu, type MenuItem } from "../../shared/ui/Menu.tsx";
import { SegmentedControl } from "../../shared/ui/SegmentedControl.tsx";
import { Badge, type Tone } from "../../shared/ui/Badge.tsx";
import { Button } from "../../shared/ui/Button.tsx";
import { Icon } from "../../shared/ui/Icon.tsx";
import { ICON_LG } from "../../shared/sizes.ts";

const MAX_IMAGE_BYTES = 20 * 1024 * 1024;

const STATUS_TONE: Record<Source["status"], Tone> = { running: "success", starting: "neutral", idle: "neutral", error: "danger" };

interface ImageUpload {
  upload: (file: File) => Promise<ImageInfo | null>;
  error: string | null;
}

function useImageUpload(): ImageUpload {
  const [error, setError] = useState<string | null>(null);
  const upload = async (file: File): Promise<ImageInfo | null> => {
    setError(null);
    if (file.type !== "image/png" && file.type !== "image/jpeg") {
      setError("Only PNG and JPEG images are supported");
      return null;
    }
    if (file.size > MAX_IMAGE_BYTES) {
      setError("The image is larger than 20 MB");
      return null;
    }
    const label = file.name.replace(/\.[^.]+$/, "") || "Image";
    const posted = await postFile<{ ok: boolean; image?: ImageInfo }>("/api/v1/images", label, file, file.type);
    if (!posted?.ok || !posted.body.ok || !posted.body.image) {
      setError(posted?.body.error ?? "Upload failed");
      return null;
    }
    return posted.body.image;
  };
  return { upload, error };
}

interface SelectFieldProps {
  label: string;
  value: string;
  disabled?: boolean;
  onChange: (value: string) => void;
  children: ReactNode;
}

export function SelectField({ label, value, disabled, onChange, children }: SelectFieldProps): ReactNode {
  const id = useId();
  return (
    <div className="g-field">
      <label className="g-label" htmlFor={id}>
        {label}
      </label>
      <div className="g-native">
        <select id={id} className="g-input g-native-select" disabled={disabled} value={value} onChange={(e) => onChange(e.target.value)}>
          {children}
        </select>
        <Icon name="keyboard_arrow_down" className="g-native-icon" />
      </div>
    </div>
  );
}

interface WindowGridProps {
  draft: SettingsDraft;
  windows: WindowInfo[];
  disabled: boolean;
  onChange: (windowId: string) => void;
}

// The core sends no screenshots, so a cell shows the app icon where the mockup shows a thumbnail.
function WindowGrid({ draft, windows, disabled, onChange }: WindowGridProps): ReactNode {
  const { state } = useCore();
  const name = useId();
  const kept = draft.windowId === "" ? draft.window : null;
  return (
    <>
      {kept && (
        <p className="video-note">
          Current window: {windowLabel(kept)} (not open). Choose another one to change it.
        </p>
      )}
      {windows.length === 0 ? (
        <p className="video-note">No windows found. Open the app you want to show, and allow screen recording if macOS has not asked yet.</p>
      ) : (
        <div role="radiogroup" aria-label="Window" className="win-grid g-scroll">
          {windows.map((w) => (
            <label key={w.windowId} className="win-cell" data-checked={draft.windowId === String(w.windowId)}>
              <input
                type="radio"
                className="sr-only"
                name={name}
                value={w.windowId}
                disabled={disabled}
                checked={draft.windowId === String(w.windowId)}
                onChange={() => onChange(String(w.windowId))}
              />
              <span className="win-shot" aria-hidden="true">
                {w.bundleId !== null ? (
                  <AppIcon bundleId={w.bundleId} version={state.runningApps.find((a) => a.bundleId === w.bundleId)?.iconVersion ?? null} size={20} />
                ) : (
                  <Icon name="web_asset" size={ICON_LG} />
                )}
              </span>
              <span className="win-app">{w.appName}</span>
              <span className="caption win-title">{w.title}</span>
            </label>
          ))}
        </div>
      )}
    </>
  );
}

interface FieldsProps {
  kind: SourceKindId;
  draft: SettingsDraft;
  video: VideoState;
  disabled: boolean;
  onChange: (draft: SettingsDraft) => void;
  onUpload: (file: File) => void;
}

function SettingsFields({ kind, draft, video, disabled, onChange, onUpload }: FieldsProps): ReactNode {
  const set = (patch: Partial<SettingsDraft>): void => onChange({ ...draft, ...patch });
  const colorId = useId();
  const fileId = useId();
  switch (kind) {
    case "camera":
      return (
        <SelectField label="Camera" disabled={disabled} value={draft.deviceUid} onChange={(deviceUid) => set({ deviceUid })}>
          <option value="">First camera</option>
          {video.cameras.map((c) => (
            <option key={c.uid} value={c.uid}>
              {c.name}
            </option>
          ))}
        </SelectField>
      );
    case "display":
      return (
        <SelectField label="Display" disabled={disabled} value={draft.displayId} onChange={(displayId) => set({ displayId })}>
          <option value="">Main display</option>
          {video.displays.map((d) => (
            <option key={d.id} value={String(d.id)}>
              {d.name} ({d.width}x{d.height})
            </option>
          ))}
        </SelectField>
      );
    case "window":
      return <WindowGrid draft={draft} windows={video.windows} disabled={disabled} onChange={(windowId) => set({ windowId })} />;
    case "image":
      return (
        <>
          <SelectField label="Image" disabled={disabled} value={draft.imageId} onChange={(imageId) => set({ imageId })}>
            <option value="">None</option>
            {video.images.map((i) => (
              <option key={i.id} value={i.id}>
                {i.name} ({i.width}x{i.height})
              </option>
            ))}
          </SelectField>
          <div className="g-field">
            <label className="g-label" htmlFor={fileId}>
              Upload PNG or JPEG
            </label>
            <input
              id={fileId}
              type="file"
              accept="image/png,image/jpeg"
              disabled={disabled}
              onChange={(e: ChangeEvent<HTMLInputElement>) => {
                const file = e.target.files?.[0];
                e.target.value = "";
                if (file) onUpload(file);
              }}
            />
          </div>
        </>
      );
    case "color":
      return (
        <div className="g-field">
          <label className="g-label" htmlFor={colorId}>
            Color
          </label>
          <input id={colorId} type="color" disabled={disabled} value={draft.color} onChange={(e) => set({ color: e.target.value })} />
        </div>
      );
  }
}

function SourceRow({ source }: { source: Source }): ReactNode {
  const { state, online, send } = useCore();
  const [dialog, setDialog] = useState<"rename" | "settings" | null>(null);
  const items: MenuItem[] = [
    { label: "Rename", icon: "edit", onSelect: () => setDialog("rename") },
    { label: "Settings", icon: "tune", onSelect: () => setDialog("settings") },
    { kind: "separator" },
    { label: "Remove source", icon: "delete", danger: true, onSelect: () => void send({ type: "removeSource", source: source.id }) },
  ];

  return (
    <li className="video-row">
      <Icon name={SOURCE_ICON[source.kind]} />
      <span className="video-pick">
        <span className="truncate video-name">{source.name}</span>
        <span className="caption">
          {SOURCE_KIND_LABEL[source.kind]} · {sourceDetail(source, state.video)}
        </span>
        {source.message && <span className="video-note">{source.message}</span>}
      </span>
      <Badge tone={STATUS_TONE[source.status]}>{source.status}</Badge>
      <Menu label={`Options for source ${source.name}`} items={items} disabled={!online} />
      {dialog === "rename" && (
        <PromptDialog
          title={`Rename ${source.name}`}
          label="Source name"
          initial={source.name}
          submitLabel="Rename"
          onSubmit={(name) => name !== source.name && void send({ type: "updateSource", source: source.id, name })}
          onClose={() => setDialog(null)}
        />
      )}
      {dialog === "settings" && <SourceSettingsDialog source={source} onClose={() => setDialog(null)} />}
    </li>
  );
}

function SourceSettingsDialog({ source, onClose }: { source: Source; onClose: () => void }): ReactNode {
  const { state, online, send } = useCore();
  const [draft, setDraft] = useState<SettingsDraft>(() => draftFromSettings(source.settings, state.video.windows));
  const { upload, error } = useImageUpload();
  const formId = useId();
  return (
    <Dialog
      title={`Settings of ${source.name}`}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary" disabled={!online || !draftIsComplete(source.kind, draft, state.video.windows)}>
            Apply
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="video-form"
        method="dialog"
        onSubmit={(e) => {
          e.preventDefault();
          void send({ type: "updateSource", source: source.id, settings: settingsFromDraft(source.kind, draft, state.video.windows) });
          onClose();
        }}
      >
        <SettingsFields
          kind={source.kind}
          draft={draft}
          video={state.video}
          disabled={!online}
          onChange={setDraft}
          onUpload={async (file) => {
            const image = await upload(file);
            if (image) setDraft((d) => ({ ...d, imageId: image.id }));
          }}
        />
        {error && (
          <p className="hint" role="status">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}

export function SourcesPanel(): ReactNode {
  const { state, online, send } = useCore();
  const { sources, images } = state.video;
  return (
    <section className="video-sources" aria-labelledby="sources-h">
      <div className="video-colhead">
        <h2 className="g-h3" id="sources-h">
          Sources
        </h2>
      </div>
      {sources.length === 0 && <p className="video-empty">No sources yet. Add one from the layers.</p>}
      <ul>
        {sources.map((s) => (
          <SourceRow key={s.id} source={s} />
        ))}
      </ul>
      {images.length > 0 && (
        <>
          <div className="video-colhead">
            <h3 className="g-label">Images</h3>
          </div>
          <ul>
            {images.map((i) => (
              <li className="video-row" key={i.id}>
                <Icon name="image" />
                <span className="video-pick">
                  <span className="truncate video-name">{i.name}</span>
                  <span className="caption">
                    {i.width}x{i.height}
                  </span>
                </span>
                <Menu
                  label={`Options for image ${i.name}`}
                  disabled={!online}
                  items={[{ label: "Remove image", icon: "delete", danger: true, onSelect: () => void send({ type: "removeImage", image: i.id }) }]}
                />
              </li>
            ))}
          </ul>
        </>
      )}
    </section>
  );
}

type AddKind = SourceKindId | "existing";

// A new source is added to the library first; its layer is added as soon as the core reports the source.
export function AddSourceDialog({ scene, onClose }: { scene: Scene; onClose: () => void }): ReactNode {
  const { state, online, send } = useCore();
  const { video } = state;
  const [kind, setKind] = useState<AddKind>("window");
  const [name, setName] = useState("");
  const [draft, setDraft] = useState<SettingsDraft>(EMPTY_DRAFT);
  const [existingId, setExistingId] = useState("");
  const [waitingFor, setWaitingFor] = useState<ReadonlySet<string> | null>(null);
  const { upload, error } = useImageUpload();
  const nameId = useId();
  const formId = useId();

  const created = waitingFor ? video.sources.find((s) => !waitingFor.has(s.id)) : undefined;
  const placed = useRef(false);
  useEffect(() => {
    if (!created || placed.current) return;
    placed.current = true;
    void send({ type: "addLayer", scene: scene.id, source: created.id });
    onClose();
  }, [created, scene.id, send, onClose]);

  const items = [
    ...SOURCE_KINDS.map((k) => ({ value: k, label: SOURCE_KIND_LABEL[k] })),
    ...(video.sources.length > 0 ? [{ value: "existing" as const, label: "Existing" }] : []),
  ];
  const chosen = video.sources.some((s) => s.id === existingId) ? existingId : (video.sources[0]?.id ?? "");
  const complete = kind === "existing" ? chosen !== "" : draftIsComplete(kind, draft, video.windows);

  const submit = async (): Promise<void> => {
    if (kind === "existing") {
      await send({ type: "addLayer", scene: scene.id, source: chosen });
      onClose();
      return;
    }
    const settings = settingsFromDraft(kind, draft, video.windows);
    const fallback = "appName" in settings && settings.appName ? settings.appName : SOURCE_KIND_LABEL[kind];
    const source = { kind, name: name.trim() || fallback, settings } as NewSource;
    const before = new Set(video.sources.map((s) => s.id));
    const result = await send({ type: "addSource", source });
    if (result.ok) setWaitingFor(before);
  };

  return (
    <Dialog
      title={`Add source to ${scene.name}`}
      size="lg"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" form={formId} variant="primary" disabled={!online || !complete || waitingFor !== null}>
            Add layer
          </Button>
        </>
      }
    >
      <form
        id={formId}
        className="video-form"
        method="dialog"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <SegmentedControl label="Source type" items={items} value={kind} onChange={setKind} />
        {kind === "existing" ? (
          <SelectField label="Source" disabled={!online} value={chosen} onChange={setExistingId}>
            {video.sources.map((s) => (
              <option key={s.id} value={s.id}>
                {s.name} ({SOURCE_KIND_LABEL[s.kind]})
              </option>
            ))}
          </SelectField>
        ) : (
          <>
            <SettingsFields
              kind={kind}
              draft={draft}
              video={video}
              disabled={!online}
              onChange={setDraft}
              onUpload={async (file) => {
                const image = await upload(file);
                if (image) setDraft((d) => ({ ...d, imageId: image.id }));
              }}
            />
            <div className="g-field">
              <label className="g-label" htmlFor={nameId}>
                Name
              </label>
              <input id={nameId} className="g-input" disabled={!online} placeholder={SOURCE_KIND_LABEL[kind]} value={name} onChange={(e) => setName(e.target.value)} />
            </div>
          </>
        )}
        {error && (
          <p className="hint" role="status">
            {error}
          </p>
        )}
      </form>
    </Dialog>
  );
}
