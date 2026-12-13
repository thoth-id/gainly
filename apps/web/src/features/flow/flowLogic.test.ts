import assert from "node:assert/strict";
import { test } from "node:test";
import type { Effect } from "@app/client";
import { activeSends, audioTarget, buildAudioFlow, buildVideoFlow, CLOSED_ID, curvePath, joinNames, describeNode, edgePaths, factsOf, inPort, linkedTo, navigate, nodeMap, outPort, pathOf, relativeBox, viewOf, type FlowEdge } from "./flowLogic.ts";
import { initialState, applyCommand } from "../../mock/testCore.ts";

test("ports sit on the middle of the right and left edges", () => {
  const box = { left: 10, top: 20, width: 100, height: 40 };
  assert.deepEqual(outPort(box), { x: 110, y: 40 });
  assert.deepEqual(inPort(box), { x: 10, y: 40 });
});

test("boxes are relative to the diagram", () => {
  const box = relativeBox({ left: 130, top: 90, width: 50, height: 20 }, { left: 100, top: 60, width: 500, height: 300 });
  assert.deepEqual(box, { left: 30, top: 30, width: 50, height: 20 });
});

test("a curve leaves and enters horizontally", () => {
  assert.equal(curvePath({ x: 0, y: 0 }, { x: 200, y: 100 }), "M 0 0 C 100 0, 100 100, 200 100");
});

test("a curve keeps a minimum pull when the cards are close", () => {
  assert.equal(curvePath({ x: 0, y: 0 }, { x: 10, y: 50 }), "M 0 0 C 28 0, -18 50, 10 50");
});

test("edge paths skip edges whose cards are not measured", () => {
  const edges: FlowEdge[] = [
    { id: "a>b", from: "a", to: "b", line: "solid", active: true, animated: false, label: null },
    { id: "a>c", from: "a", to: "c", line: "solid", active: true, animated: false, label: null },
  ];
  const boxes = new Map([
    ["a", { left: 0, top: 0, width: 10, height: 10 }],
    ["b", { left: 110, top: 0, width: 10, height: 10 }],
  ]);
  const paths = edgePaths(edges, boxes);
  assert.deepEqual([...paths.keys()], ["a>b"]);
  assert.equal(paths.get("a>b"), "M 10 5 C 60 5, 60 5, 110 5");
});

test("a path covers everything upstream and downstream", () => {
  const e = (from: string, to: string): FlowEdge => ({ id: `${from}>${to}`, from, to, line: "solid", active: true, animated: false, label: null });
  const edges = [e("i1", "c1"), e("i2", "c2"), e("c1", "m1"), e("c1", "m2"), e("c2", "m2"), e("m1", "o1")];
  const hl = pathOf("c1", edges);
  assert.deepEqual([...hl.nodes].sort(), ["c1", "i1", "m1", "m2", "o1"]);
  assert.deepEqual([...hl.edges].sort(), ["c1>m1", "c1>m2", "i1>c1", "m1>o1"]);
});

test("arrow keys move inside a column and across columns", () => {
  const cols = [["a1", "a2", "a3"], ["b1", "b2"], [], ["c1"]];
  const y: Record<string, number> = { a1: 0, a2: 100, a3: 200, b1: 10, b2: 190, c1: 50 };
  const at = (id: string): number => y[id] ?? 0;
  assert.equal(navigate(cols, "a1", "ArrowDown", at), "a2");
  assert.equal(navigate(cols, "a1", "ArrowUp", at), null);
  assert.equal(navigate(cols, "a3", "ArrowDown", at), null);
  assert.equal(navigate(cols, "a3", "ArrowRight", at), "b2");
  assert.equal(navigate(cols, "a1", "ArrowRight", at), "b1");
  assert.equal(navigate(cols, "b2", "ArrowRight", at), "c1");
  assert.equal(navigate(cols, "c1", "ArrowLeft", at), "b1");
  assert.equal(navigate(cols, "c1", "ArrowRight", at), null);
  assert.equal(navigate(cols, "zz", "ArrowRight", at), null);
});

test("the audio flow describes a channel with its inputs, sends and muted sends", () => {
  const state = initialState();
  const browser = state.channels.find((c) => c.id === "app-1");
  assert.ok(browser);
  browser.sends.stream.volume = 0.8;
  const model = buildAudioFlow(state);
  const text = describeNode(nodeMap(model).get("ch:app-1")!, nodeMap(model), model.edges);
  assert.equal(text, "Browser channel: from Chrome (not running), Safari; to Personal 100%, Stream 80%; Chat muted");
});

test("a send at 0 is dashed and described as such", () => {
  const state = initialState();
  const music = state.channels.find((c) => c.id === "app-2");
  assert.ok(music);
  music.sends.stream.volume = 0;
  const model = buildAudioFlow(state);
  const edge = model.edges.find((e) => e.id === "ch:app-2>mix:stream");
  assert.equal(edge?.line, "dashed");
  assert.equal(edge?.label, "at 0%");
});

test("apps that follow System get a dotted line to the System channel", () => {
  const model = buildAudioFlow(initialState());
  const edge = model.edges.find((e) => e.from === "app:com.apple.Notes");
  assert.equal(edge?.to, "ch:system");
  assert.equal(edge?.line, "dotted");
  const nodes = nodeMap(model);
  assert.match(describeNode(nodes.get("ch:system")!, nodes, model.edges), /from All other audio, Notes \(follows System\), Slack \(follows System\)/);
});

test("hidden mixes drop out of the flow and are listed", () => {
  const state = initialState();
  const call = state.mixes.find((m) => m.id === "chat");
  assert.ok(call);
  call.hidden = true;
  const model = buildAudioFlow(state);
  assert.deepEqual(model.hiddenMixes, ["chat"]);
  assert.equal(model.columns.find((c) => c.id === "mixes")?.nodes.length, 2);
  assert.ok(model.edges.every((e) => !e.to.endsWith(":chat")));
});

test("the mix card reports its mix state", () => {
  const state = initialState();
  const stream = state.mixes.find((m) => m.id === "stream");
  assert.ok(stream);
  stream.muted = true;
  const model = buildAudioFlow(state);
  const nodes = nodeMap(model);
  assert.match(describeNode(nodes.get("mix:stream")!, nodes, model.edges), /^Stream mix, muted: from /);
  assert.match(describeNode(nodes.get("mix:stream")!, nodes, model.edges), /; Alerts muted, Music at 0%, Voice muted, Virtual Stream muted$/);
  assert.equal(model.edges.find((e) => e.id === "mix:stream>out:stream")?.line, "dashed");
  assert.equal(nodes.get("out:stream")?.muted, true);
});

test("the video flow links sources to scenes and the live scene to outputs", () => {
  const state = initialState();
  const model = buildVideoFlow(state);
  const live = state.video.activeSceneId;
  assert.deepEqual(
    model.edges.filter((e) => e.to.startsWith("out:")).map((e) => [e.from, e.to, e.line]),
    [[`scene:${live}`, "out:window", "dashed"]],
  );
  const nodes = nodeMap(model);
  assert.equal(describeNode(nodes.get(`scene:${live}`)!, nodes, model.edges), "Cam scene, live: from Camera; Output window closed");
});

test("a hidden layer makes a dashed source line", () => {
  const state = initialState();
  const scene = state.video.scenes.find((s) => s.id === "scene-screen");
  assert.ok(scene);
  const layer = scene.layers.find((l) => l.sourceId === "src-camera");
  assert.ok(layer);
  layer.visible = false;
  const edge = buildVideoFlow(state).edges.find((e) => e.id === "src:src-camera>scene:scene-screen");
  assert.equal(edge?.line, "dashed");
  assert.equal(edge?.label, "hidden");
});

test("a few sounds are inputs of the soundboard channel, one card each", () => {
  const state = initialState();
  state.sounds = state.sounds.slice(0, 2);
  state.playing = [state.sounds[0]!.id];
  const model = buildAudioFlow(state);
  const nodes = nodeMap(model);
  const first = nodes.get(`snd:${state.sounds[0]!.id}`);
  assert.equal(first?.emoji, state.sounds[0]!.emoji);
  assert.equal(first?.state, "playing");
  assert.equal(describeNode(nodes.get("ch:soundboard")!, nodes, model.edges).startsWith("Soundboard channel: from Air horn, Bell;"), true);
});

test("many sounds collapse into one card and none shows an empty card", () => {
  const state = initialState();
  const model = buildAudioFlow(state);
  const group = nodeMap(model).get("in:sounds");
  assert.equal(group?.title, `${state.sounds.length} sounds`);
  assert.equal(model.edges.filter((e) => e.to === "ch:soundboard").length, 1);
  state.playing = ["snd-horn", "snd-bell"];
  assert.deepEqual(nodeMap(buildAudioFlow(state)).get("in:sounds")?.badges, [{ text: "2 playing", tone: "ok" }]);

  state.sounds = [];
  state.playing = [];
  const empty = buildAudioFlow(state);
  assert.equal(nodeMap(empty).get("in:sounds")?.title, "No sounds");
  assert.equal(empty.edges.find((e) => e.from === "in:sounds")?.line, "dashed");
});

test("joinNames reads as a sentence", () => {
  assert.equal(joinNames([]), "");
  assert.equal(joinNames(["Personal"]), "Personal");
  assert.equal(joinNames(["Personal", "Stream"]), "Personal and Stream");
  assert.equal(joinNames(["Personal", "Chat", "Stream"]), "Personal, Chat and Stream");
});

test("a muted channel has no active sends and its edges are dashed and labelled", () => {
  const state = initialState();
  const music = state.channels.find((c) => c.id === "app-2")!;
  applyCommand(state, { type: "setChannelMute", channel: music.id, muted: true });
  assert.deepEqual(activeSends(music, state.mixes), []);
  const model = buildAudioFlow(state);
  const card = nodeMap(model).get("ch:app-2")!;
  assert.equal(card.muted, true);
  assert.equal(card.meta, "Muted in all mixes");
  const edges = model.edges.filter((e) => e.from === "ch:app-2" && e.to.startsWith("mix:"));
  assert.ok(edges.length > 0 && edges.every((e) => e.line === "dashed" && e.label === "channel muted"));
  assert.equal(music.sends.personal.muted, false);
});

test("activeSends skips muted sends and sends at 0", () => {
  const state = initialState();
  const music = state.channels.find((c) => c.id === "app-2");
  assert.ok(music);
  music.sends.stream.volume = 0;
  music.sends.chat.muted = true;
  assert.deepEqual(activeSends(music, state.mixes).map((m) => m.id), ["personal"]);
});

test("channel cards point at the mixes they send to", () => {
  const state = initialState();
  const browser = state.channels.find((c) => c.id === "app-1");
  assert.ok(browser);
  const model = buildAudioFlow(state);
  const card = nodeMap(model).get("ch:app-1")!;
  assert.deepEqual(card.sends?.filter((x) => x.on).map((x) => x.ref.name), ["Personal", "Stream"]);
  assert.equal(card.meta, "2/3 sends on");
  assert.deepEqual(card.sends?.map((x) => [x.ref.mix, x.on]), [["personal", true], ["chat", false], ["stream", true]]);
  for (const mix of ["personal", "chat", "stream"] as const) browser.sends[mix].muted = true;
  const none = nodeMap(buildAudioFlow(state)).get("ch:app-1")!;
  assert.deepEqual(none.sends?.map((x) => [x.ref.mix, x.on]), [["personal", false], ["chat", false], ["stream", false]]);
  assert.equal(none.meta, "0/3 sends on");
});

test("input cards say what they are and route to a channel", () => {
  const model = buildAudioFlow(initialState());
  const nodes = nodeMap(model);
  assert.equal(nodes.get("app:com.apple.Notes")?.meta, "App");
  assert.deepEqual(model.edges.filter((e) => e.from === "app:com.apple.Notes").map((e) => e.to), ["ch:system"]);
  assert.equal(nodes.get("in:system")?.level?.id, "system");
  assert.equal(factsOf(nodes.get("app:com.apple.Notes")!, nodes, model.edges), "App; to System");
});

test("an app that is not running is dotted and quiet", () => {
  const state = initialState();
  state.runningApps = [];
  const model = buildAudioFlow(state);
  const app = model.columns[0]?.nodes.find((n) => n.kind === "app");
  assert.ok(app);
  assert.equal(app.muted, true);
  assert.equal(app.meta, "App, not running");
  assert.equal(model.edges.find((e) => e.from === app.id)?.line, "dotted");
});

test("output cards say which mix feeds them", () => {
  const nodes = nodeMap(buildAudioFlow(initialState()));
  assert.equal(nodes.get("out:chat")?.meta, "Fed by Chat");
  assert.deepEqual(nodes.get("out:chat")?.level, { kind: "mix", id: "chat" });
  assert.equal(nodes.get("out:personal")?.meta, "Fed by Personal");
});

test("the personal output card shows the mix the headphones play", () => {
  const state = initialState();
  state.listen = "chat";
  const model = buildAudioFlow(state);
  const out = nodeMap(model).get("out:personal")!;
  assert.equal(out.meta, "Fed by Chat");
  assert.deepEqual(out.level, { kind: "mix", id: "chat" });
  const into = model.edges.filter((e) => e.to === "out:personal").map((e) => [e.from, e.line]);
  assert.deepEqual(into, [["mix:personal", "dashed"], ["mix:chat", "solid"]]);
  assert.deepEqual(model.edges.filter((e) => e.to === "out:chat").map((e) => [e.from, e.line]), [["mix:chat", "solid"]]);

  state.listen = "none";
  const silent = buildAudioFlow(state);
  assert.equal(nodeMap(silent).get("out:personal")?.meta, "Silent");
  assert.equal(nodeMap(silent).get("out:personal")?.level, null);
  assert.equal(nodeMap(silent).get("out:personal")?.muted, true);
  assert.deepEqual(silent.edges.filter((e) => e.to === "out:personal").map((e) => [e.from, e.line]), [["mix:personal", "dashed"]]);
});

test("the alert sounds flow into the Alerts channel and keep out of chat and stream", () => {
  const state = initialState();
  const model = buildAudioFlow(state);
  const nodes = nodeMap(model);
  assert.equal(nodes.get("in:alerts")?.title, "Alert sounds");
  assert.deepEqual(model.edges.filter((e) => e.from === "in:alerts").map((e) => e.to), ["ch:alerts"]);
  assert.deepEqual(model.edges.filter((e) => e.from === "ch:alerts").map((e) => [e.to, e.line]), [["mix:personal", "solid"], ["mix:chat", "dashed"], ["mix:stream", "dashed"]]);
});

test("only active solid edges are animated", () => {
  const state = initialState();
  const music = state.channels.find((c) => c.id === "app-2");
  assert.ok(music);
  for (const c of state.channels) c.capture = { active: false, reasons: [] };
  state.mic.active = false;
  state.playing = [];
  music.capture = { active: true, reasons: ["personal"] };
  const model = buildAudioFlow(state);
  const animated = model.edges.filter((e) => e.animated).map((e) => e.id);
  assert.deepEqual(animated, ["app:com.spotify.client>proc:app-2", "ch:app-2>mix:personal", "proc:app-2>ch:app-2", "mix:personal>out:personal"]);
  assert.ok(model.edges.every((e) => !e.animated || e.line === "solid"));
});

test("a mix card counts the sends that feed it", () => {
  const nodes = nodeMap(buildAudioFlow(initialState()));
  assert.match(nodes.get("mix:personal")?.meta ?? "", /^\d+ sends?, \d+%$/);
});

test("arrow keys prefer a connected card, Home and End reach the ends of a column", () => {
  const cols = [["a1", "a2"], ["b1", "b2", "b3"]];
  const at = (id: string): number => ({ a1: 0, a2: 100, b1: 0, b2: 90, b3: 200 })[id] ?? 0;
  assert.equal(navigate(cols, "a1", "ArrowRight", at), "b1");
  assert.equal(navigate(cols, "a1", "ArrowRight", at, new Set(["b3"])), "b3");
  assert.equal(navigate(cols, "b2", "Home", at), "b1");
  assert.equal(navigate(cols, "b2", "End", at), "b3");
});

test("linked cards are the direct neighbours", () => {
  const e = (from: string, to: string): FlowEdge => ({ id: `${from}>${to}`, from, to, line: "solid", active: true, animated: false, label: null });
  assert.deepEqual([...linkedTo("c", [e("a", "c"), e("c", "d"), e("x", "y")])].sort(), ["a", "d"]);
});

test("Open in Audio goes to the strip of a card or the channel it is routed through", () => {
  const nodes = nodeMap(buildAudioFlow(initialState()));
  assert.deepEqual(audioTarget(nodes.get("ch:app-1")!), { channelId: "app-1" });
  assert.deepEqual(audioTarget(nodes.get("mix:chat")!), { mixId: "chat" });
  assert.deepEqual(audioTarget(nodes.get("in:system")!), { channelId: "system" });
  assert.deepEqual(audioTarget(nodes.get("out:chat")!), { mixId: "chat" });
  assert.equal(audioTarget(nodeMap(buildVideoFlow(initialState())).values().next().value!), null);
});

const micEffect = (state: ReturnType<typeof initialState>, kind: "noiseSuppression" | "gain"): Effect => {
  const effect = state.channels.find((c) => c.kind === "mic")?.effects.find((e) => e.kind === kind);
  assert.ok(effect);
  return effect;
};

test("the mic goes through one processing card, hidden while its effects are off", () => {
  const state = initialState();
  for (const c of state.channels) if (c.kind !== "mic") c.effects = [];
  const ids = (model: ReturnType<typeof buildAudioFlow>): string[] => model.columns.map((c) => c.id);
  const both = buildAudioFlow(state);
  assert.deepEqual(ids(both), ["inputs", "processing", "channels", "mixes", "outputs"]);
  assert.deepEqual(both.columns[1]?.nodes.map((n) => n.id), ["proc:mic"]);
  assert.deepEqual(both.edges.filter((e) => e.to === "proc:mic" || e.from === "proc:mic").map((e) => e.id), ["in:mic>proc:mic", "proc:mic>ch:mic"]);
  assert.ok(!both.edges.some((e) => e.id === "in:mic>ch:mic"));
  const channelIds = both.columns[2]?.nodes.map((n) => n.id) ?? [];
  const slots = both.columns[1]?.slots ?? [];
  assert.equal(slots.length, channelIds.length);
  assert.deepEqual(slots.map((n) => n?.id ?? null), channelIds.map((id) => (id === "ch:mic" ? "proc:mic" : null)));
  assert.ok(slots.some((n) => n !== null));
  const kinds = (): string[] => nodeMap(buildAudioFlow(state)).get("proc:mic")?.stages.map((s) => s.kind) ?? [];
  assert.deepEqual(kinds(), ["noiseSuppression", "gain"]);

  micEffect(state, "noiseSuppression").enabled = false;
  assert.deepEqual(kinds(), ["gain"]);

  micEffect(state, "noiseSuppression").enabled = true;
  micEffect(state, "gain").enabled = false;
  assert.deepEqual(kinds(), ["noiseSuppression"]);

  micEffect(state, "noiseSuppression").enabled = false;
  const none = buildAudioFlow(state);
  assert.deepEqual(ids(none), ["inputs", "channels", "mixes", "outputs"]);
  assert.ok(none.edges.some((e) => e.id === "in:mic>ch:mic"));
  assert.ok(none.columns.every((c) => !c.slots));
  micEffect(state, "gain").enabled = true;
  micEffect(state, "gain").params = { db: 0 };
  assert.ok(!buildAudioFlow(state).columns.some((c) => c.id === "processing"));
});

test("an app channel with a chain gets its own card between its app and the channel, at its slot", () => {
  const model = buildAudioFlow(initialState());
  const voice = nodeMap(model).get("proc:app-3");
  assert.equal(voice?.title, "Voice processing");
  assert.deepEqual(voice?.stages.map((s) => s.kind), ["noiseSuppression"]);
  assert.deepEqual(voice?.level, { kind: "effect", id: "voice-noise-suppression" });
  assert.deepEqual(audioTarget(voice!), { channelId: "app-3" });
  assert.deepEqual(model.edges.filter((e) => e.to === "proc:app-3" || e.from === "proc:app-3").map((e) => e.id).sort(), ["app:com.hnc.Discord>proc:app-3", "app:us.zoom.xos>proc:app-3", "proc:app-3>ch:app-3"]);
  assert.ok(!model.edges.some((e) => e.to === "ch:app-3" && e.from !== "proc:app-3"));
  const channelIds = model.columns.find((c) => c.id === "channels")?.nodes.map((n) => n.id) ?? [];
  const slots = model.columns.find((c) => c.id === "processing")?.slots ?? [];
  assert.deepEqual(slots.map((n) => n?.id ?? null), channelIds.map((id) => (id === "ch:mic" ? "proc:mic" : id === "ch:app-2" ? "proc:app-2" : id === "ch:app-3" ? "proc:app-3" : null)));
  const hl = pathOf("proc:app-3", model.edges);
  assert.ok(hl.nodes.has("app:com.hnc.Discord") && hl.nodes.has("ch:app-3"));
});

test("a channel whose effects do nothing gets no card, and the column goes when no channel has one", () => {
  const state = initialState();
  const browser = state.channels.find((c) => c.id === "app-1");
  assert.ok(browser);
  browser.effects = [
    { id: "off-noise", kind: "noiseSuppression", enabled: false, params: { strength: 0.5 } },
    { id: "zero-gain", kind: "gain", enabled: true, params: { db: 0 } },
  ];
  const model = buildAudioFlow(state);
  assert.ok(!nodeMap(model).has("proc:app-1"));
  assert.ok(model.edges.some((e) => e.id === "app:com.apple.Safari>ch:app-1"));
  for (const c of state.channels) c.effects = c.id === "app-1" ? c.effects : [];
  assert.ok(!buildAudioFlow(state).columns.some((c) => c.id === "processing"));
});

test("two channels with chains each get a card, in channel order", () => {
  const state = initialState();
  const model = buildAudioFlow(state);
  assert.deepEqual(model.columns.find((c) => c.id === "processing")?.nodes.map((n) => n.id), ["proc:mic", "proc:app-2", "proc:app-3"]);
  assert.deepEqual(nodeMap(model).get("proc:app-2")?.stages.map((s) => [s.title, s.detail]), [["Gain", "+4.0 dB"]]);
  assert.deepEqual(nodeMap(model).get("proc:app-2")?.level, { kind: "effect", id: "music-gain" });
  assert.deepEqual(model.edges.filter((e) => e.to === "proc:mic").map((e) => e.id), ["in:mic>proc:mic"]);
});

test("the processing card follows the chain order", () => {
  const state = initialState();
  const mic = state.channels.find((c) => c.kind === "mic");
  assert.ok(mic);
  mic.effects.reverse();
  assert.deepEqual(nodeMap(buildAudioFlow(state)).get("proc:mic")?.stages.map((s) => s.kind), ["gain", "noiseSuppression"]);
});

test("the processing card lists its steps in order with their status and reads the last effect level", () => {
  const state = initialState();
  const noise = micEffect(state, "noiseSuppression");
  noise.status = { state: "loading", latencyMs: 0, misses: 0 };
  const card = nodeMap(buildAudioFlow(state)).get("proc:mic")!;
  assert.deepEqual(card.level, { kind: "effect", id: "mic-gain" });
  assert.deepEqual(card.stages.map((s) => [s.title, s.detail, s.badges]), [
    ["Noise suppression", "70%", [{ text: "Loading", tone: "plain" }]],
    ["Gain", "+6.0 dB", [{ text: "+6.0 dB", tone: "ok" }]],
  ]);
  noise.status = { state: "active", latencyMs: 50, misses: 0 };
  assert.deepEqual(nodeMap(buildAudioFlow(state)).get("proc:mic")?.stages[0]?.badges, [{ text: "+50 ms", tone: "ok" }]);
  noise.status = { state: "failed", latencyMs: 0, misses: 0 };
  assert.deepEqual(nodeMap(buildAudioFlow(state)).get("proc:mic")?.stages[0]?.badges, [{ text: "Failed", tone: "bad" }]);
});

test("the processing card opens the Mic strip in Audio and sits on the path from the microphone to the Mic channel", () => {
  const model = buildAudioFlow(initialState());
  const nodes = nodeMap(model);
  assert.deepEqual(audioTarget(nodes.get("proc:mic")!), { channelId: "mic" });
  const hl = pathOf("proc:mic", model.edges);
  assert.ok(hl.nodes.has("in:mic") && hl.nodes.has("ch:mic"));
  assert.equal(describeNode(nodes.get("proc:mic")!, nodes, model.edges), "Mic processing chain, Noise suppression 70%, +50 ms, then Gain +6.0 dB: from Elgato Wave:3; to Mic");
});

test("an edge is active when it carries sound: a send that is on, a running app, even one that follows System", () => {
  const state = initialState();
  const music = state.channels.find((c) => c.id === "app-2");
  assert.ok(music);
  music.sends.stream.volume = 0;
  music.sends.chat.muted = true;
  const model = buildAudioFlow(state);
  const edge = (id: string): FlowEdge | undefined => model.edges.find((e) => e.id === id);
  assert.equal(edge("ch:app-2>mix:stream")?.active, false);
  assert.equal(edge("ch:app-2>mix:chat")?.active, false);
  assert.equal(edge("ch:app-2>mix:personal")?.active, true);
  assert.equal(edge("app:com.apple.Notes>ch:system")?.line, "dotted");
  assert.equal(edge("app:com.apple.Notes>ch:system")?.active, true);
  const chrome = model.edges.find((e) => e.from.startsWith("app:") && e.label?.includes("not running"));
  assert.ok(chrome);
  assert.equal(chrome.active, false);
  assert.ok(model.edges.every((e) => e.line !== "solid" || e.active));
});

test("only active edges are drawn until a card is selected", () => {
  const model = buildAudioFlow(initialState());
  const view = viewOf(model, null, false);
  assert.ok(view.edges.length < model.edges.length);
  assert.ok(view.edges.every((e) => e.active));
  assert.equal(view.hiddenEdges, model.edges.length - view.edges.length);
  assert.ok(view.hiddenEdges > 0);
  assert.deepEqual(view.legend.map((l) => l.line), ["solid", "dotted"]);
});

test("selecting a card reveals its inactive edges and clearing hides them again", () => {
  const model = buildAudioFlow(initialState());
  const inactive = model.edges.filter((e) => e.from === "ch:app-1" && !e.active);
  assert.ok(inactive.length > 0);
  const hidden = viewOf(model, null, false).edges.map((e) => e.id);
  for (const e of inactive) assert.ok(!hidden.includes(e.id));
  const selected = viewOf(model, "ch:app-1", false);
  for (const e of inactive) assert.ok(selected.edges.some((x) => x.id === e.id));
  assert.ok(selected.legend.some((l) => l.line === "dashed"));
  assert.deepEqual(viewOf(model, null, false).edges.map((e) => e.id), hidden);
});

test("closed apps fold into one summary at the end of Sources, and expand in place", () => {
  const state = initialState();
  const model = buildAudioFlow(state);
  const closedIds = model.columns.flatMap((c) => c.nodes).filter((n) => n.closed).map((n) => n.id);
  assert.ok(closedIds.length > 0);
  const folded = viewOf(model, null, false);
  assert.equal(folded.closed?.id, CLOSED_ID);
  assert.equal(folded.closed?.label, `${closedIds.length} app${closedIds.length === 1 ? "" : "s"} closed`);
  assert.equal(folded.closed?.expanded, false);
  assert.deepEqual(folded.closed?.nodes, []);
  assert.ok(folded.columns[0]?.nodes.every((n) => !n.closed));
  const open = viewOf(model, null, true);
  assert.equal(open.closed?.expanded, true);
  assert.deepEqual(open.closed?.nodes.map((n) => n.id), closedIds);
});

test("the closed summary counts in the singular and hides when no app is closed", () => {
  const state = initialState();
  const closed = buildAudioFlow(state).columns[0]?.nodes.filter((n) => n.closed) ?? [];
  state.overrides = state.overrides.filter((o) => state.runningApps.some((a) => a.bundleId === o.bundleId) || o.bundleId === closed[0]?.id.replace("app:", ""));
  assert.equal(viewOf(buildAudioFlow(state), null, false).closed?.label, "1 app closed");
  state.overrides = state.overrides.filter((o) => state.runningApps.some((a) => a.bundleId === o.bundleId));
  assert.equal(viewOf(buildAudioFlow(state), null, false).closed, null);
});

test("selecting a closed app lists the closed apps and shows its dotted edge", () => {
  const model = buildAudioFlow(initialState());
  const app = model.columns[0]?.nodes.find((n) => n.closed);
  assert.ok(app);
  const folded = viewOf(model, null, false);
  assert.ok(!folded.edges.some((e) => e.from === app.id));
  const view = viewOf(model, app.id, false);
  assert.equal(view.closed?.expanded, true);
  const edge = view.edges.find((e) => e.from === app.id);
  assert.equal(edge?.active, false);
  assert.equal(edge?.line, "dotted");
});

test("edges to cards that are not on screen are not drawn", () => {
  const model = buildAudioFlow(initialState());
  const app = model.columns[0]?.nodes.find((n) => n.closed);
  assert.ok(app);
  const view = viewOf(model, "ch:app-1", false);
  assert.ok(view.edges.every((e) => e.from !== app.id));
});

test("the video flow marks hidden layers and a closed output as inactive", () => {
  const model = buildVideoFlow(initialState());
  assert.ok(model.edges.every((e) => e.active === (e.line === "solid")));
});
