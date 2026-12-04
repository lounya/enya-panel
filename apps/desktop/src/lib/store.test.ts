import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { formatBpm, parseBpm } from "./bpm";
import * as daemon from "./daemon";
import { labelFor } from "./i18n";
import { PanelStore } from "./store.svelte";
import { errorText } from "./store.svelte";

vi.mock("./daemon", () => ({
  setCapability: vi.fn(),
  state: vi.fn(),
  scan: vi.fn(),
  tone: vi.fn(),
  toneScreen: vi.fn(),
  presetSelect: vi.fn(),
  tools: vi.fn(),
  cloneEq: vi.fn(),
  connect: vi.fn(),
  capabilities: vi.fn(),
  daemonStatus: vi.fn(),
  disconnect: vi.fn(),
  presets: vi.fn(),
  libraryList: vi.fn(),
  libraryGet: vi.fn(),
  libraryRename: vi.fn(),
  libraryCopy: vi.fn(),
  libraryDelete: vi.fn(),
  libraryImport: vi.fn(),
  libraryExport: vi.fn(),
  libraryCapabilities: vi.fn(),
  libraryUpdate: vi.fn(),
  libraryCreate: vi.fn(),
  presetPull: vi.fn(),
  presetPush: vi.fn(),
  factoryPresets: vi.fn(),
  factoryRestore: vi.fn(),
}));

const writeOk = {
  type: "value",
  data: { value: { type: "integer", data: 0 } },
};

function stateRead(bank: number, missing: unknown[] = []) {
  return {
    type: "state",
    data: {
      state: { tone_set: { bank, presets: [0, 0, 0, 0] } },
      missing,
    },
  } as never;
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function connectedStatus() {
  return { type: "status", data: { pid: 1, connected: true, device: null } } as never;
}

function offlineStatus() {
  return { type: "status", data: { pid: 1, connected: false, device: null } } as never;
}

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(daemon.setCapability).mockResolvedValue(writeOk as never);
});

describe("panel store snapshots", () => {
  it("merges tone into state without dropping mixer", () => {
    const store = new PanelStore();
    store.state = { mixer: { switch: 1 } } as never;
    store.applyTone({ dist: { gain: 30 } } as never);
    expect((store.state as any).tone.dist.gain).toBe(30);
    expect((store.state as any).mixer.switch).toBe(1);
  });

  it("keeps a failed tone block disabled after a snapshot", () => {
    const store = new PanelStore();
    store.state = { mixer: { switch: 1 } } as never;
    store.applyTone({ dist: { gain: 30 } } as never, [
      { reason: "timeout", paths: ["tone.dist.gain"] },
    ] as never);
    expect(store.missing).toEqual([
      { reason: "timeout", paths: ["tone.dist.gain"] },
    ]);
  });

  it("applies tone when state is still null", () => {
    const store = new PanelStore();
    store.applyTone({ dist: { gain: 30 } } as never);
    expect((store.state as any).tone.dist.gain).toBe(30);
    expect((store.state as any).mixer).toBeNull();
  });

  it("merges clone eq into state without dropping tone", () => {
    const store = new PanelStore();
    store.state = { tone: { dist: { gain: 30 } } } as never;
    store.applyCloneEq({ gains: [13] } as never);
    expect((store.state as any).clone_eq.gains[0]).toBe(13);
    expect((store.state as any).tone.dist.gain).toBe(30);
  });

  it("replaces only the tone issues on a snapshot", () => {
    const store = new PanelStore();
    store.missing = [
      { reason: "timeout", paths: ["tone.dist.gain"] },
      { reason: "timeout", paths: ["mixer.channels.line_out"] },
    ] as never;
    store.applyTone({} as never, [
      { reason: "unsupported", paths: ["tone.comp"] },
    ] as never);
    expect(store.missing).toEqual([
      { reason: "timeout", paths: ["mixer.channels.line_out"] },
      { reason: "unsupported", paths: ["tone.comp"] },
    ]);
  });

  it("merges tools into state without dropping tone", () => {
    const store = new PanelStore();
    store.state = { tone: { dist: { gain: 30 } } } as never;
    store.applyTools({ bpm: 80 } as never);
    expect((store.state as any).tools.bpm).toBe(80);
    expect((store.state as any).tone.dist.gain).toBe(30);
  });
});

describe("tools bpm", () => {
  it("shows tools bpm with the forty offset", () => {
    expect(formatBpm(0)).toBe("40 BPM");
    expect(formatBpm(80)).toBe("120 BPM");
    expect(formatBpm(220)).toBe("260 BPM");
    expect(parseBpm("120")).toBe(80);
    expect(parseBpm("20")).toBe(0);
    expect(parseBpm("300")).toBe(220);
    expect(parseBpm("abc")).toBe(0);
  });
});

describe("panel store write routing", () => {
  it("refreshes only the tone snapshot after a tone write", async () => {
    const store = new PanelStore();
    const tone = vi.spyOn(store, "refreshTone").mockResolvedValue(undefined);
    const tools = vi.spyOn(store, "refreshTools").mockResolvedValue(undefined);
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);

    const sent = await store.setCapability(
      "tone.effects.dist.gain",
      { type: "integer", data: 5 },
      false,
    );

    expect(sent).toBe(true);
    expect(tone).toHaveBeenCalledTimes(1);
    expect(tools).not.toHaveBeenCalled();
    expect(state).not.toHaveBeenCalled();
  });

  it("refreshes only the clone snapshot after a clone EQ write", async () => {
    const store = new PanelStore();
    const tone = vi.spyOn(store, "refreshTone").mockResolvedValue(undefined);
    const clone = vi.spyOn(store, "refreshCloneEq").mockResolvedValue(undefined);
    const tools = vi.spyOn(store, "refreshTools").mockResolvedValue(undefined);
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);

    const sent = await store.setCapability(
      "tone.eq.clone.gain0",
      { type: "integer", data: 13 },
      false,
    );

    expect(sent).toBe(true);
    expect(clone).toHaveBeenCalledTimes(1);
    expect(tone).not.toHaveBeenCalled();
    expect(tools).not.toHaveBeenCalled();
    expect(state).not.toHaveBeenCalled();
  });

  it("refreshes only the tools snapshot after a tools write", async () => {
    const store = new PanelStore();
    const tone = vi.spyOn(store, "refreshTone").mockResolvedValue(undefined);
    const tools = vi.spyOn(store, "refreshTools").mockResolvedValue(undefined);
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);

    await store.setCapability("tools.loop_volume", { type: "integer", data: 5 }, false);

    expect(tools).toHaveBeenCalledTimes(1);
    expect(tone).not.toHaveBeenCalled();
    expect(state).not.toHaveBeenCalled();
  });

  it("refreshes the full state after a mixer write", async () => {
    const store = new PanelStore();
    const tone = vi.spyOn(store, "refreshTone").mockResolvedValue(undefined);
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);

    await store.setCapability("mixer.channels.line_out", { type: "integer", data: 5 }, false);

    expect(state).toHaveBeenCalledTimes(1);
    expect(tone).not.toHaveBeenCalled();
  });
});

const fxSlots = [
  "tone.effects.fx.pre_delay",
  "tone.effects.fx.level",
  "tone.effects.fx.rate",
  "tone.effects.fx.depth",
  "tone.effects.fx.range",
  "tone.effects.fx.mix",
];

describe("panel store baselines", () => {
  it("remembers the first value only", () => {
    const store = new PanelStore();
    store.rememberBaseline("a", 30);
    store.rememberBaseline("a", 40);
    expect(store.baselineFor("a")).toBe(30);
  });

  it("keeps zero as a baseline", () => {
    const store = new PanelStore();
    store.rememberBaseline("a", 0);
    store.rememberBaseline("a", 5);
    expect(store.baselineFor("a")).toBe(0);
  });

  it("ignores null", () => {
    const store = new PanelStore();
    store.rememberBaseline("a", null);
    expect(store.baselineFor("a")).toBeUndefined();
  });

  it("keeps a baseline after a successful write and refresh", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.tone).mockResolvedValue({
      type: "tone",
      data: { tone: {}, missing: [] },
    } as never);
    store.rememberBaseline("tone.effects.fx.level", 30);

    const sent = await store.setCapability(
      "tone.effects.fx.level",
      { type: "integer", data: 40 },
      false,
    );

    expect(sent).toBe(true);
    expect(store.baselineFor("tone.effects.fx.level")).toBe(30);
  });

  it("keeps a baseline across a successful refreshState", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();

    expect(store.baselineFor("a")).toBe(30);
  });

  it("clears on a preset change", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("a")).toBeUndefined();
  });

  it("does not clear again on a repeated refresh of the new preset", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();
    expect(store.baselineFor("a")).toBeUndefined();

    store.rememberBaseline("a", 50);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("a")).toBe(50);
  });

  it("does not clear on a null tone_set", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.state).mockResolvedValueOnce({
      type: "state",
      data: {
        state: { tone_set: null },
        missing: [{ paths: ["tone_set.bank"], reason: "timeout" }],
      },
    } as never);
    await store.refreshState();

    expect(store.baselineFor("a")).toBe(30);

    store.rememberBaseline("b", 40);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("b")).toBeUndefined();
  });

  it("does not clear on a partial non-null tone_set", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.state).mockResolvedValueOnce(
      stateRead(1, [{ paths: ["tone_set.presets"], reason: "timeout" }]),
    );
    await store.refreshState();

    expect(store.baselineFor("a")).toBe(30);

    store.rememberBaseline("b", 40);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("b")).toBeUndefined();
  });

  it("selectPreset clears baselines before a partial follow-up read", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.presetSelect).mockResolvedValue(writeOk as never);
    vi.mocked(daemon.state).mockResolvedValueOnce(
      stateRead(1, [{ paths: ["tone_set.presets"], reason: "timeout" }]),
    );
    const selected = await store.selectPreset(1, 0);

    expect(selected).toBe(true);
    expect(store.baselineFor("a")).toBeUndefined();

    store.rememberBaseline("b", 40);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(2));
    await store.refreshState();

    expect(store.baselineFor("b")).toBe(40);
  });

  it("clears on connectTo even with the same preset", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    vi.mocked(daemon.connect).mockResolvedValue({
      type: "connected",
      data: { device: { id: "dev", name: "Enya", rssi: null, supported: true } },
    } as never);
    vi.mocked(daemon.capabilities).mockResolvedValue({
      type: "capabilities",
      data: { profile_id: "nexg2/0", hardware_verified: true, capabilities: [] },
    } as never);
    vi.mocked(daemon.state).mockResolvedValueOnce(
      stateRead(0, [{ paths: ["tone_set.bank"], reason: "timeout" }]),
    );
    const connected = await store.connectTo({ type: "id", data: { id: "dev" } });

    expect(connected).toBe(true);
    expect(store.baselineFor("a")).toBeUndefined();

    store.rememberBaseline("b", 40);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("b")).toBe(40);
  });

  it("clears the six FX slots but keeps switch and type", async () => {
    const store = new PanelStore();
    const kept = ["tone.effects.fx.switch", "tone.effects.fx.type"];
    [...kept, ...fxSlots].forEach((id, index) => store.rememberBaseline(id, index + 1));
    vi.mocked(daemon.tone).mockResolvedValue({
      type: "tone",
      data: { tone: {}, missing: [] },
    } as never);

    await store.setCapability("tone.effects.fx.type", { type: "integer", data: 1 }, false);

    for (const slot of fxSlots) {
      expect(store.baselineFor(slot)).toBeUndefined();
    }
    expect(store.baselineFor("tone.effects.fx.switch")).toBe(1);
    expect(store.baselineFor("tone.effects.fx.type")).toBe(2);
  });

  it("resetSession clears baselines and the key", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);

    // An in-flight refreshState that resolves after resetSession still assigns
    // state and calls syncPresetEpoch; the reset counter only keeps Reset
    // disabled until that read finishes.
    vi.mocked(daemon.daemonStatus).mockResolvedValue({
      type: "status",
      data: { pid: 1, connected: false, device: null },
    } as never);
    await store.refreshStatus();

    expect(store.baselineFor("a")).toBeUndefined();

    store.rememberBaseline("b", 40);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(1));
    await store.refreshState();

    expect(store.baselineFor("b")).toBe(40);
  });

  it("resetting to the baseline keeps the baseline", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue(stateRead(0));
    store.rememberBaseline("global.screen_light", 30);

    const sent = await store.setCapability(
      "global.screen_light",
      { type: "integer", data: 30 },
      false,
    );

    expect(sent).toBe(true);
    expect(store.baselineFor("global.screen_light")).toBe(30);
  });
});

describe("panel store refresh guard", () => {
  it("holds refreshing until the last read-back", async () => {
    const store = new PanelStore();
    const first = deferred<never>();
    const second = deferred<never>();
    vi.mocked(daemon.state)
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise);

    const firstRead = store.refreshState();
    const secondRead = store.refreshState();
    expect(store.refreshing).toBe(true);

    first.resolve(stateRead(0) as never);
    await firstRead;
    expect(store.refreshing).toBe(true);

    second.resolve(stateRead(0) as never);
    await secondRead;
    expect(store.refreshing).toBe(false);
  });

  it("holds refreshing during a tone read-back", async () => {
    const store = new PanelStore();
    const read = deferred<never>();
    vi.mocked(daemon.tone).mockReturnValue(read.promise);

    const pending = store.refreshTone();
    expect(store.refreshing).toBe(true);

    read.resolve({ type: "tone", data: { tone: {}, missing: [] } } as never);
    await pending;
    expect(store.refreshing).toBe(false);
  });

  it("selectPreset raises refreshing during the state read", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.presetSelect).mockResolvedValue(writeOk as never);
    const read = deferred<never>();
    vi.mocked(daemon.state).mockReturnValue(read.promise);

    const pending = store.selectPreset(1, 0);
    await vi.waitFor(() => expect(store.refreshing).toBe(true));

    read.resolve(stateRead(1) as never);
    await pending;
    expect(store.refreshing).toBe(false);
  });

  it("holds busy during the write and refreshing during the read-back", async () => {
    const store = new PanelStore();
    const write = deferred<never>();
    vi.mocked(daemon.setCapability).mockReturnValue(write.promise);
    const read = deferred<never>();
    vi.mocked(daemon.state).mockReturnValue(read.promise);

    const pending = store.setCapability(
      "global.screen_light",
      { type: "integer", data: 40 },
      false,
    );
    expect(store.busy).toBe(true);
    expect(store.refreshing).toBe(false);

    write.resolve(writeOk as never);
    await vi.waitFor(() => expect(store.refreshing).toBe(true));
    expect(store.busy).toBe(false);

    read.resolve(stateRead(0) as never);
    await pending;
    expect(store.busy).toBe(false);
    expect(store.refreshing).toBe(false);
  });

  it("releases busy after a failed write", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.setCapability).mockResolvedValue({
      type: "error",
      data: { message: "nope" },
    } as never);

    const sent = await store.setCapability(
      "global.screen_light",
      { type: "integer", data: 40 },
      false,
    );

    expect(sent).toBe(false);
    expect(store.busy).toBe(false);
  });

  it("releases refreshing after a failed refresh", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockRejectedValue(new Error("boom"));

    await store.refreshState();

    expect(store.refreshing).toBe(false);
  });

  it("resetSession leaves the counter to the in-flight read", async () => {
    const store = new PanelStore();
    const read = deferred<never>();
    vi.mocked(daemon.state).mockReturnValue(read.promise);

    const pending = store.refreshState();
    expect(store.refreshing).toBe(true);

    // The in-flight refreshState still assigns state and calls syncPresetEpoch
    // after resetSession; only the refreshing counter is asserted here.
    vi.mocked(daemon.daemonStatus).mockResolvedValue({
      type: "status",
      data: { pid: 1, connected: false, device: null },
    } as never);
    await store.refreshStatus();
    expect(store.refreshing).toBe(true);

    read.resolve(stateRead(0) as never);
    await pending;
    expect(store.refreshing).toBe(false);
  });
});

function toneScreenRead(overrides: Record<string, unknown> = {}) {
  return {
    type: "tone_screen",
    data: {
      tone: { dist: { gain: 30 } },
      active_state: 1,
      tone_set: { bank: 0, presets: [0, 0, 0, 0] },
      preset_name: { bank: 0, preset: 0, name: "Lead" },
      missing: [],
      ...overrides,
    },
  } as never;
}

describe("panel store tone screen", () => {
  it("refreshToneScreen makes one request and updates the fields", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.toneScreen).mockResolvedValueOnce(toneScreenRead());
    await store.refreshToneScreen();
    expect(daemon.toneScreen).toHaveBeenCalledTimes(1);
    expect(store.state?.tone?.dist?.gain).toBe(30);
    expect(store.state?.active_state).toBe(1);
    expect(store.presets).toEqual([{ bank: 0, preset: 0, name: "Lead" }]);
  });

  it("refreshToneScreen resets baselines on a preset change", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshState();
    store.rememberBaseline("a", 30);
    vi.mocked(daemon.toneScreen).mockResolvedValueOnce(
      toneScreenRead({
        tone_set: { bank: 0, presets: [1, 0, 0, 0] },
        preset_name: { bank: 0, preset: 1, name: "Crunch" },
      }),
    );
    await store.refreshToneScreen();
    expect(store.baselineFor("a")).toBeUndefined();
  });

  it("refreshToneScreen_drops_a_missing_name", async () => {
    const store = new PanelStore();
    store.presets = [{ bank: 0, preset: 1, name: "Stale" }];
    vi.mocked(daemon.toneScreen).mockResolvedValueOnce(
      toneScreenRead({
        tone_set: { bank: 0, presets: [1, 0, 0, 0] },
        preset_name: null,
      }),
    );
    await store.refreshToneScreen();
    expect(store.presets.find((entry) => entry.bank === 0 && entry.preset === 1)).toBeUndefined();
  });
});

describe("panel store errors", () => {
  it("maps a rejected invoke to a typed error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockRejectedValue({
      code: "transport",
      message: "socket gone",
      details: null,
    });
    await store.refreshState();
    expect(store.errorCode).toBe("transport");
    expect(labelFor("error.transport")).not.toBe("error.transport");
    expect(store.errorText).toBe(labelFor("error.transport"));
  });

  it("prefers a known reason over the generic code text", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "unavailable",
        message: "snapshot timed out",
        details: { type: "reason", data: { reason: "snapshot_timeout" } },
      },
    } as never);
    await store.refreshState();
    expect(labelFor("error.reason.snapshot_timeout")).not.toBe("error.reason.snapshot_timeout");
    expect(store.errorText).toBe(labelFor("error.reason.snapshot_timeout"));
  });

  it("a new action clears the previous error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockRejectedValue({
      code: "transport",
      message: "socket gone",
      details: null,
    });
    await store.refreshState();
    expect(store.errorText).not.toBeNull();

    vi.mocked(daemon.scan).mockResolvedValue({ type: "devices", data: { devices: [] } } as never);
    await store.scan();
    expect(store.errorText).toBeNull();
    expect(store.errorCode).toBeNull();
  });

  it("unknown_reason_falls_back_to_the_daemon_message", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "unavailable",
        message: "vendor detail",
        details: { type: "reason", data: { reason: "not_translated" } },
      },
    } as never);
    await store.refreshState();
    expect(store.errorText).toBe("vendor detail");
  });

  it("formats a gatt cache error with its characteristic", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "transport",
        message: "gatt cache stale",
        details: {
          type: "gatt_cache",
          data: { device: "nexg", characteristic: "ab0d", property: null },
        },
      },
    } as never);
    await store.refreshState();
    expect(store.errorText).toBe(
      labelFor("error.gatt_cache.characteristic", {
        device: "nexg",
        characteristic: "ab0d",
      }),
    );
  });

  it("formats the missing gatt cache detail with the device", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "transport",
        message: "gatt cache stale",
        details: {
          type: "gatt_cache",
          data: { device: "nexg", characteristic: null, property: null },
        },
      },
    } as never);
    await store.refreshState();
    expect(store.errorText).toBe(labelFor("error.gatt_cache.missing", { device: "nexg" }));
  });

  it("formats the gatt cache property detail", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "transport",
        message: "gatt cache stale",
        details: {
          type: "gatt_cache",
          data: { device: "nexg", characteristic: "ab0d", property: "write" },
        },
      },
    } as never);
    await store.refreshState();
    expect(store.errorText).toBe(
      labelFor("error.gatt_cache.property", {
        device: "nexg",
        characteristic: "ab0d",
        property: "write",
      }),
    );
  });

  it("uses the localized code text for a mismatch detail", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "write-back mismatch",
        details: {
          type: "capability",
          data: {
            expected: { type: "integer", data: 30 },
            actual: { type: "integer", data: 31 },
          },
        },
      },
    } as never);
    await store.refreshState();
    expect(labelFor("error.effect_not_applied")).not.toBe("error.effect_not_applied");
    expect(store.errorText).toBe(labelFor("error.effect_not_applied"));
    expect(store.errorText).not.toBe("write-back mismatch");
  });

  it("falls through to the code text for a non-reason detail on unavailable", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: {
        code: "unavailable",
        message: "write-back mismatch",
        details: {
          type: "capability",
          data: {
            expected: { type: "integer", data: 30 },
            actual: { type: "integer", data: 31 },
          },
        },
      },
    } as never);
    await store.refreshState();
    expect(store.errorText).toBe(labelFor("error.unavailable"));
  });

  it("clearError resets every error field", () => {
    const store = new PanelStore();
    store.errorCode = "timeout";
    store.errorMessage = "x";
    store.errorDetails = { type: "reason", data: { reason: "snapshot_timeout" } };
    store.clearError();
    expect(store.errorCode).toBeNull();
    expect(store.errorMessage).toBeNull();
    expect(store.errorDetails).toBeNull();
    expect(store.errorText).toBeNull();
  });
});

function errorResponse(details: unknown) {
  return {
    type: "error",
    data: {
      code: "library",
      message: "daemon message",
      details,
    },
  } as never;
}

describe("library error text", () => {
  it("translates a known library reason", () => {
    expect(
      errorText(errorResponse({ type: "reason", data: { reason: "library.not_found" } })),
    ).toBe("Preset not found.");
  });

  it("falls back to the daemon message for an unknown reason", () => {
    expect(
      errorText(errorResponse({ type: "reason", data: { reason: "library.unknown" } })),
    ).toBe("daemon message");
  });

  it("names the tone block and the reason", () => {
    const text = errorText(
      errorResponse({ type: "tone_block", data: { block: "comp", reason: "mismatch" } }),
    );
    expect(text).toContain("Compressor");
    expect(text).toContain("did not stick");
    expect(text).toContain("partially updated");
  });

  it("explains a failed slot rename after the tone was written", () => {
    const text = errorText(
      errorResponse({ type: "tone_name", data: { expected: {}, actual: {} } }),
    );
    expect(text).toContain("slot name");
  });

  it("maps every tone block to a label", () => {
    for (const block of [
      "guitar_eq", "voice_eq", "bt_eq", "voice_reverb", "comp", "dist",
      "octave", "fx", "dry", "delay", "reverb",
    ]) {
      const text = errorText(
        errorResponse({ type: "tone_block", data: { block, reason: "read_back_failed" } }),
      );
      expect(text).not.toContain(block);
    }
  });

  it("returns null for a non-error response", () => {
    expect(errorText({ type: "ok" } as never)).toBeNull();
  });
});

describe("panel store status error recovery", () => {
  it("status recovery clears a status error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockRejectedValueOnce(new Error("down"));
    await store.refreshStatus();
    expect(store.errorText).not.toBeNull();
    expect(store.connection).toBe("offline");

    vi.mocked(daemon.daemonStatus).mockResolvedValueOnce(connectedStatus());
    vi.mocked(daemon.capabilities).mockResolvedValueOnce({
      type: "capabilities",
      data: { profile_id: "nexg2/0", hardware_verified: true, capabilities: [] },
    } as never);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshStatus();

    expect(store.errorText).toBeNull();
  });

  it("status recovery keeps a newer action error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockRejectedValueOnce(new Error("down"));
    await store.refreshStatus();

    vi.mocked(daemon.state).mockRejectedValueOnce({
      code: "transport",
      message: "socket gone",
      details: null,
    });
    await store.refreshState();
    const actionError = store.errorText;
    expect(actionError).not.toBeNull();

    vi.mocked(daemon.daemonStatus).mockResolvedValueOnce(connectedStatus());
    vi.mocked(daemon.capabilities).mockResolvedValueOnce({
      type: "capabilities",
      data: { profile_id: "nexg2/0", hardware_verified: true, capabilities: [] },
    } as never);
    vi.mocked(daemon.state).mockResolvedValueOnce(stateRead(0));
    await store.refreshStatus();

    expect(store.errorText).toBe(actionError);
  });
});

describe("panel store status polling", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("does not refresh state on every connected tick", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockResolvedValue(connectedStatus());
    store.startStatusPolling();
    await vi.advanceTimersByTimeAsync(3000);
    expect(daemon.state).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(3000);
    expect(daemon.state).toHaveBeenCalledTimes(1);
  });

  it("startStatusPolling is idempotent", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockResolvedValue(offlineStatus());
    store.startStatusPolling();
    store.startStatusPolling();
    await vi.advanceTimersByTimeAsync(3000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(1);
  });

  it("stop_during_an_in_flight_poll_does_not_reschedule", async () => {
    const store = new PanelStore();
    const pending = deferred<never>();
    vi.mocked(daemon.daemonStatus).mockReturnValue(pending.promise);
    store.startStatusPolling();
    await vi.advanceTimersByTimeAsync(3000);
    store.stopStatusPolling();
    pending.resolve(offlineStatus() as never);
    await vi.advanceTimersByTimeAsync(30000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(1);
  });

  it("backs off to ten seconds after an error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockRejectedValue(new Error("down"));
    store.startStatusPolling();
    await vi.advanceTimersByTimeAsync(3000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(3000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(7000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(2);
  });

  it("status_error_resets_the_session", async () => {
    const store = new PanelStore();
    store.state = { mixer: { switch: 1 } } as never;
    vi.mocked(daemon.daemonStatus).mockRejectedValue(new Error("down"));
    await store.refreshStatus();
    expect(store.connection).toBe("offline");
    expect(store.state).toBeNull();
  });

  it("stops scheduling after stopStatusPolling", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.daemonStatus).mockResolvedValue(offlineStatus());
    store.startStatusPolling();
    await vi.advanceTimersByTimeAsync(3000);
    store.stopStatusPolling();
    await vi.advanceTimersByTimeAsync(30000);
    expect(daemon.daemonStatus).toHaveBeenCalledTimes(1);
  });
});

function librarySummary(id: string, name = "Solo") {
  return {
    id,
    name,
    source: null,
    captured_at: null,
    updated_at: "2026-11-29T12:00:00Z",
  };
}

function libraryList(presets: unknown[], total: number) {
  return { type: "library_list", data: { presets, total } } as never;
}

function libraryPreset(id: string, name = "Solo"): never {
  return {
    id,
    name,
    tone: tone(),
    source: null,
    captured_at: null,
    created_at: "2026-11-30T12:00:00Z",
    updated_at: "2026-11-30T12:00:00Z",
  } as never;
}

function libraryCapabilities(neutralTone = tone(), source = "default"): never {
  return {
    type: "library_capabilities",
    data: {
      profile_id: "nexg2/0",
      hardware_verified: true,
      profile_source: source,
      capabilities: [
        sliderView("tone.effects.dist.gain", "tone.dist.gain", 0, 100),
        sliderView("tone.effects.fx.range", "tone.fx.range", 0, 100),
      ],
      neutral_tone: neutralTone,
    },
  } as never;
}

function sliderView(
  id: string,
  path: string,
  min: number,
  max: number,
): never {
  return {
    capability: {
      id,
      kind: { kind: "slider", min, max, step: 1, unit: null },
      label_key: `capability.${id}`,
      read_only: false,
      binding: { kind: "scalar", state_path: path, param: "gain", set: null },
      default: null,
      safety: "state_changing",
      visible_when: "always",
    },
    required_state_paths: [path],
    actions: { set: null, select: null, rename: null },
  } as never;
}

function tone(): never {
  return {
    guitar_eq: { switch: 0, type: 0, bands: [12, 12, 12, 12, 12, 12, 12, 12, 12, 12], level: 60 },
    voice_eq: { switch: 0, type: 0, bands: [12, 12, 12, 12, 12, 12, 12, 12, 12, 12], level: 60 },
    bt_eq: { switch: 0, type: 0, bands: [12, 12, 12, 12, 12, 12, 12, 12, 12, 12], level: 60 },
    voice_reverb: { switch: 0, type: 0, level: 50 },
    comp: { switch: 0, attack: 10, release: 10, level: 50, ratio: 5, threshold: 50 },
    dist: { switch: 0, level: 75, gain: 55, tone: 60, mix: 100 },
    octave: { switch: 0, dry: 100, wet: 50 },
    fx: { switch: 0, type: 0, pre_delay: 50, level: 60, rate: 75, depth: 13, range: 0, mix: 0 },
    dry: { switch: 0, level: 100 },
    delay: { switch: 0, type: 0, time: 450, feedback: 13, level: 50 },
    reverb: { switch: 0, type: 0, decay: 25, pre_delay: 20, lp: 75, hp: 45, level: 50 },
  } as never;
}


describe("panel store library", () => {
  it("loads the first page and the total", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryList).mockResolvedValue(
      libraryList([librarySummary("a"), librarySummary("b")], 2),
    );
    await store.refreshLibrary();
    expect(store.library.map((preset) => preset.id)).toEqual(["a", "b"]);
    expect(store.libraryTotal).toBe(2);
    expect(daemon.libraryList).toHaveBeenCalledWith(0, 200);
  });

  it("loads more with the fetched offset and deduplicates by id", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    store.library = [librarySummary("a"), librarySummary("b")] as never;
    store.libraryTotal = 4;
    store.libraryFetched = 2;
    vi.mocked(daemon.libraryList).mockResolvedValue(
      libraryList([librarySummary("b"), librarySummary("c")], 4),
    );
    await store.loadMoreLibrary();
    expect(store.library.map((preset) => preset.id)).toEqual(["a", "b", "c"]);
    expect(store.libraryTotal).toBe(4);
    expect(daemon.libraryList).toHaveBeenCalledWith(2, 200);
  });

  it("does not load more when the total is reached", async () => {
    const store = new PanelStore();
    store.library = [librarySummary("a")] as never;
    store.libraryTotal = 1;
    store.libraryFetched = 1;
    await store.loadMoreLibrary();
    expect(daemon.libraryList).not.toHaveBeenCalled();
  });

  it("works without a guitar", async () => {
    const store = new PanelStore();
    store.connection = "offline";
    vi.mocked(daemon.libraryList).mockResolvedValue(libraryList([], 0));
    await store.refreshLibrary();
    expect(daemon.libraryList).toHaveBeenCalled();
  });

  it("pulls a slot and refreshes the library and the guitar", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);
    const presets = vi.spyOn(store, "refreshPresets").mockResolvedValue(undefined);
    const library = vi.spyOn(store, "refreshLibrary").mockResolvedValue(undefined);
    vi.mocked(daemon.presetPull).mockResolvedValue({
      type: "preset_pull",
      data: { preset: { id: "a", name: "Solo" } },
    } as never);
    expect(await store.pullPreset(1, 0)).toBe(true);
    expect(daemon.presetPull).toHaveBeenCalledWith(1, 0);
    expect(state).toHaveBeenCalled();
    expect(presets).toHaveBeenCalled();
    expect(library).toHaveBeenCalled();
  });

  it("pushes a preset and refreshes the library and the guitar", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    const state = vi.spyOn(store, "refreshState").mockResolvedValue(undefined);
    const presets = vi.spyOn(store, "refreshPresets").mockResolvedValue(undefined);
    const library = vi.spyOn(store, "refreshLibrary").mockResolvedValue(undefined);
    vi.mocked(daemon.presetPush).mockResolvedValue({
      type: "preset_push",
      data: { result: { bank: 1, preset: 2, name: "Solo", tone: {} } },
    } as never);
    expect(await store.pushPreset("a", 1, 2)).toBe(true);
    expect(daemon.presetPush).toHaveBeenCalledWith("a", 1, 2, true);
    expect(state).toHaveBeenCalled();
    expect(presets).toHaveBeenCalled();
    expect(library).toHaveBeenCalled();
  });

  it("holds busy until the push returns", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    let release!: (value: unknown) => void;
    vi.mocked(daemon.presetPush).mockReturnValue(
      new Promise((resolve) => {
        release = resolve;
      }) as never,
    );
    const push = store.pushPreset("a", 1, 2);
    expect(store.busy).toBe(true);
    release({
      type: "preset_push",
      data: { result: { bank: 1, preset: 2, name: "Solo", tone: {} } },
    });
    await push;
    expect(store.busy).toBe(false);
  });

  it("keeps the failed push block in the error text", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    vi.mocked(daemon.presetPush).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: {
          type: "tone_block",
          data: { block: "comp", reason: "mismatch" },
        },
      },
    } as never);
    expect(await store.pushPreset("a", 1, 2)).toBe(false);
    expect(store.errorText).toContain("Compressor");
    expect(store.errorText).toContain("partially updated");
  });

  it("keeps the failed push block when a read-back also fails", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    vi.mocked(daemon.presetPush).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: {
          type: "tone_block",
          data: { block: "comp", reason: "mismatch" },
        },
      },
    } as never);
    vi.mocked(daemon.state).mockResolvedValue({
      type: "error",
      data: { code: "unavailable", message: "state read failed", details: null },
    } as never);
    expect(await store.pushPreset("a", 1, 2)).toBe(false);
    expect(store.errorText).toContain("Compressor");
    expect(store.errorText).toContain("partially updated");
  });

  it("updates one entry after a rename", async () => {
    const store = new PanelStore();
    store.library = [librarySummary("a"), librarySummary("b")] as never;
    vi.mocked(daemon.libraryRename).mockResolvedValue({
      type: "library_rename",
      data: { preset: librarySummary("a", "Lead") },
    } as never);
    vi.mocked(daemon.libraryList).mockResolvedValue(
      libraryList([librarySummary("a", "Lead"), librarySummary("b")], 2),
    );
    expect(await store.renameLibraryPreset("a", "Lead")).toBe(true);
    expect(store.library.map((preset) => preset.name)).toEqual(["Lead", "Solo"]);
  });

  it("refreshes the list after copy, delete and import", async () => {
    const store = new PanelStore();
    const refresh = vi.spyOn(store, "refreshLibrary").mockResolvedValue(undefined);
    vi.mocked(daemon.libraryCopy).mockResolvedValue({
      type: "library_copy",
      data: { preset: librarySummary("a-copy") },
    } as never);
    vi.mocked(daemon.libraryDelete).mockResolvedValue({ type: "ok" } as never);
    vi.mocked(daemon.libraryImport).mockResolvedValue({
      type: "library_import",
      data: { result: { imported: 1, renamed: 0 } },
    } as never);

    expect(await store.copyLibraryPreset("a")).toBe(true);
    expect(await store.deleteLibraryPreset("a")).toBe(true);
    expect(await store.importLibrary("/tmp/in.json")).toEqual({
      imported: 1,
      renamed: 0,
    });
    expect(refresh).toHaveBeenCalledTimes(3);
  });

  it("returns the exported count", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryExport).mockResolvedValue({
      type: "library_export",
      data: { exported: 3 },
    } as never);
    expect(await store.exportLibrary("/tmp/out.json", ["a"], true)).toBe(3);
    expect(daemon.libraryExport).toHaveBeenCalledWith("/tmp/out.json", ["a"], true);
  });

  it("keeps the reason of a library error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "error",
      data: {
        code: "library",
        message: "too much data",
        details: {
          type: "reason",
          data: { reason: "library.too_large" },
        },
      },
    } as never);
    await store.refreshLibrary();
    expect(store.errorReason).toBe("library.too_large");
  });
});

describe("panel store library editor", () => {
  it("opens a record and its capabilities together", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    const opened = await store.openLibraryEditor("id-1");
    expect(opened).toBe(true);
    expect(store.libraryEditor?.isNew).toBe(false);
    expect(store.libraryEditor?.name).toBe("Solo");
    expect(store.libraryEditor?.dirty).toBe(false);
    expect(store.libraryEditor?.profileSource).toBe("default");
    expect(daemon.libraryGet).toHaveBeenCalledWith("id-1");
    expect(daemon.libraryCapabilities).toHaveBeenCalledWith("id-1");
  });

  it("creates a new editor on the neutral tone and allows saving it unchanged", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    const opened = await store.startNewLibraryPreset("New");
    expect(opened).toBe(true);
    expect(store.libraryEditor?.isNew).toBe(true);
    expect(store.libraryEditor?.dirty).toBe(false);
    expect(store.libraryEditorCanSave).toBe(true);
  });

  it("does not allow saving an untouched existing record", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    expect(store.libraryEditorCanSave).toBe(false);
  });

  it("marks the draft dirty and saves with the expected timestamp", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    expect(store.libraryEditor?.dirty).toBe(true);
    expect(store.libraryEditorCanSave).toBe(true);
    vi.mocked(daemon.libraryUpdate).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    const saved = await store.saveLibraryDraft();
    expect(saved).toBe(true);
    expect(daemon.libraryUpdate).toHaveBeenCalledWith(
      "id-1",
      expect.objectContaining({ dist: expect.objectContaining({ gain: 77 }) }),
      "2026-11-30T12:00:00Z",
    );
    expect(store.libraryEditor).toBeNull();
  });

  it("closes the editor only after the list refresh", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    vi.mocked(daemon.libraryUpdate).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    let release!: () => void;
    let started!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    const refreshStarted = new Promise<void>((resolve) => {
      started = resolve;
    });
    vi.mocked(daemon.libraryList).mockImplementation(async () => {
      started();
      await gate;
      return { type: "library_list", data: { presets: [], total: 0 } } as never;
    });
    const pending = store.saveLibraryDraft();
    await refreshStarted;
    expect(store.libraryEditor).not.toBeNull();
    expect(store.libraryEditor?.busy).toBe(true);
    release();
    expect(await pending).toBe(true);
    expect(store.libraryEditor).toBeNull();
  });

  it("keeps the editor open on conflict", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    vi.mocked(daemon.libraryUpdate).mockResolvedValue(
      errorResponse({ type: "reason", data: { reason: "library.conflict" } }),
    );
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    const saved = await store.saveLibraryDraft();
    expect(saved).toBe(false);
    expect(store.libraryEditor).not.toBeNull();
    expect(store.libraryEditor?.errorReason).toBe("library.conflict");
    expect(store.libraryEditor?.error).toBeTruthy();
    expect(store.errorReason).toBe("library.conflict");
    expect(store.errorText).toBe(labelFor("library.conflict"));
    expect(store.errorText).not.toBe(labelFor("library.reason.mismatch"));
    store.setLibraryDraftValue(view, { type: "integer", data: 78 });
    expect(store.libraryEditor?.errorReason).toBe("library.conflict");
    expect(store.libraryEditorCanSave).toBe(false);
  });

  it("keeps the editor open with a retry when capabilities fail", async () => {
    const store = new PanelStore();
    store.libraryAvailable = true;
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(
      errorResponse({ type: "reason", data: { reason: "library.unavailable" } }),
    );
    const opened = await store.openLibraryEditor("id-1");
    expect(opened).toBe(false);
    expect(store.libraryEditor).toBeNull();
    expect(store.libraryEditorError?.presetId).toBe("id-1");
    expect(store.libraryEditorError?.message).toBeTruthy();
    expect(store.libraryAvailable).toBe(true);
  });

  it("keeps the editor open on not_found", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    vi.mocked(daemon.libraryUpdate).mockResolvedValue(
      errorResponse({ type: "reason", data: { reason: "library.not_found" } }),
    );
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    const saved = await store.saveLibraryDraft();
    expect(saved).toBe(false);
    expect(store.libraryEditor?.errorReason).toBe("library.not_found");
    expect(store.libraryEditor?.error).toBeTruthy();
    store.setLibraryDraftValue(view, { type: "integer", data: 78 });
    expect(store.libraryEditor?.errorReason).toBe("library.not_found");
    expect(store.libraryEditorCanSave).toBe(false);
    vi.mocked(daemon.libraryCreate).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-2", "Solo 2") },
    } as never);
    const savedAsNew = await store.saveDraftAsNew("Solo 2");
    expect(savedAsNew).toBe(true);
    expect(store.libraryEditor).toBeNull();
  });

  it("clears the unavailable flag after a successful refresh", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryList).mockResolvedValueOnce(
      errorResponse({
        type: "reason",
        data: { reason: "library.unavailable" },
      }),
    );
    await store.refreshLibrary();
    expect(store.libraryAvailable).toBe(false);
    expect(store.libraryErrorText).toBeTruthy();
    store.clearError();
    expect(store.libraryErrorText).toBeTruthy();
    vi.mocked(daemon.libraryList).mockResolvedValueOnce({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    await store.refreshLibrary();
    expect(store.libraryAvailable).toBe(true);
    expect(store.libraryErrorText).toBeNull();
  });

  it("keeps the library available after a file error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    await store.refreshLibrary();
    expect(store.libraryAvailable).toBe(true);
    vi.mocked(daemon.libraryExport).mockResolvedValueOnce(
      errorResponse({
        type: "reason",
        data: { reason: "library.io" },
      }),
    );
    await store.exportLibrary("/tmp/out.json", null, false);
    expect(store.libraryAvailable).toBe(true);
    expect(store.libraryErrorText).toBeNull();
  });

  it("refuses pull and push when the library is unavailable", async () => {
    const store = new PanelStore();
    store.libraryAvailable = false;
    expect(await store.pullPreset(0, 0)).toBe(false);
    expect(await store.pushPreset("id-1", 0, 0)).toBe(false);
    expect(daemon.presetPull).not.toHaveBeenCalled();
    expect(daemon.presetPush).not.toHaveBeenCalled();
  });

  it("retries a failed editor load", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities)
      .mockResolvedValueOnce(
        errorResponse({
          type: "reason",
          data: { reason: "library.unavailable" },
        }),
      )
      .mockResolvedValueOnce(libraryCapabilities());
    expect(await store.openLibraryEditor("id-1")).toBe(false);
    expect(store.libraryEditorError).not.toBeNull();
    expect(await store.retryLibraryEditor()).toBe(true);
    expect(store.libraryEditorError).toBeNull();
    expect(store.libraryEditor?.name).toBe("Solo");
  });

  it("keeps the load error when a reload fails", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    vi.mocked(daemon.libraryGet).mockResolvedValueOnce(
      errorResponse({
        type: "reason",
        data: { reason: "library.unavailable" },
      }),
    );
    expect(await store.reloadLibraryEditor()).toBe(false);
    expect(store.libraryEditor).toBeNull();
    expect(store.libraryEditorError).not.toBeNull();
  });

  it("keeps the editor open when save-as-new fails", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.startNewLibraryPreset("New");
    vi.mocked(daemon.libraryCreate).mockResolvedValue(
      errorResponse({
        type: "reason",
        data: { reason: "library.invalid_value" },
      }),
    );
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    expect(await store.saveDraftAsNew("New")).toBe(false);
    expect(store.libraryEditor?.errorReason).toBe("library.invalid_value");
    expect(store.libraryEditor?.error).toBeTruthy();
  });

  it("shows a retry when the editor load rejects", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockRejectedValue(new Error("socket closed"));
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    expect(await store.openLibraryEditor("id-1")).toBe(false);
    expect(store.libraryEditorError).not.toBeNull();
    expect(store.libraryEditorLoading).toBe(false);
    expect(store.libraryAvailable).toBe(false);
  });

  it("sets libraryLoading while refreshing", async () => {
    const store = new PanelStore();
    let resolveList!: (value: never) => void;
    vi.mocked(daemon.libraryList).mockReturnValue(
      new Promise((resolve) => {
        resolveList = resolve;
      }) as never,
    );
    const pending = store.refreshLibrary();
    await Promise.resolve();
    expect(store.libraryLoading).toBe(true);
    resolveList({ type: "library_list", data: { presets: [], total: 0 } } as never);
    await pending;
    expect(store.libraryLoading).toBe(false);
  });

  it("starts a fresh fetch after a mutation", async () => {
    const store = new PanelStore();
    let resolveFirst!: (value: never) => void;
    vi.mocked(daemon.libraryList)
      .mockReturnValueOnce(
        new Promise((resolve) => {
          resolveFirst = resolve;
        }) as never,
      )
      .mockResolvedValueOnce({
        type: "library_list",
        data: { presets: [libraryPreset("id-2", "New")], total: 1 },
      } as never);
    const first = store.refreshLibrary();
    await Promise.resolve();
    const second = store.refreshLibrary(true);
    resolveFirst({ type: "library_list", data: { presets: [], total: 0 } } as never);
    await Promise.all([first, second]);
    expect(daemon.libraryList).toHaveBeenCalledTimes(2);
    expect(store.library.map((preset) => preset.id)).toEqual(["id-2"]);
  });

  it("ignores a load that finishes after cancel", async () => {
    const store = new PanelStore();
    let resolveCaps!: (value: never) => void;
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockReturnValue(
      new Promise((resolve) => {
        resolveCaps = resolve;
      }) as never,
    );
    const pending = store.openLibraryEditor("id-1");
    store.discardLibraryDraft();
    resolveCaps(libraryCapabilities());
    expect(await pending).toBe(false);
    expect(store.libraryEditor).toBeNull();
    expect(store.libraryEditorError).toBeNull();
  });

  it("ignores a load failure that lands after cancel", async () => {
    const store = new PanelStore();
    const read = deferred<never>();
    vi.mocked(daemon.libraryGet).mockReturnValue(read.promise);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    const pending = store.openLibraryEditor("id-1");
    store.discardLibraryDraft();
    read.reject(new Error("socket closed"));
    expect(await pending).toBe(false);
    expect(store.libraryEditor).toBeNull();
    expect(store.libraryEditorError).toBeNull();
    expect(store.errorText).toBeNull();
  });

  it("warns that a rejected save may have applied", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    vi.mocked(daemon.libraryUpdate).mockRejectedValue(new Error("socket closed"));
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    expect(await store.saveLibraryDraft()).toBe(false);
    expect(store.libraryEditor?.errorReason).toBe("library.possibly_saved");
    expect(store.libraryEditor?.busy).toBe(false);
  });

  it("keeps busy while a rejected create refreshes the list", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.startNewLibraryPreset("New");
    vi.mocked(daemon.libraryCreate).mockRejectedValue(new Error("socket closed"));
    let resolveList!: (value: never) => void;
    vi.mocked(daemon.libraryList).mockReturnValue(
      new Promise((resolve) => {
        resolveList = resolve;
      }) as never,
    );
    const pending = store.createLibraryPreset();
    await Promise.resolve();
    expect(store.libraryEditor?.busy).toBe(true);
    resolveList({ type: "library_list", data: { presets: [], total: 0 } } as never);
    expect(await pending).toBe(false);
    expect(store.libraryEditor?.busy).toBe(false);
    expect(store.libraryEditor?.errorReason).toBe("library.possibly_created");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    expect(store.libraryEditor?.errorReason).toBe("library.possibly_created");
    expect(store.libraryEditorCanSave).toBe(false);
  });

  it("keeps the create error in the editor", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.startNewLibraryPreset("New");
    vi.mocked(daemon.libraryCreate).mockResolvedValue(
      errorResponse({
        type: "reason",
        data: { reason: "library.invalid_value" },
      }),
    );
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    const created = await store.createLibraryPreset();
    expect(created).toBe(false);
    expect(store.libraryEditor?.errorReason).toBe("library.invalid_value");
    expect(store.libraryEditor?.error).toContain("daemon message");
  });

  it("saves a missing record as a new one", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.libraryGet).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-1") },
    } as never);
    vi.mocked(daemon.libraryCapabilities).mockResolvedValue(libraryCapabilities());
    await store.openLibraryEditor("id-1");
    const view = store.libraryEditor!.capabilities[0];
    store.setLibraryDraftValue(view, { type: "integer", data: 77 });
    vi.mocked(daemon.libraryCreate).mockResolvedValue({
      type: "library_preset",
      data: { preset: libraryPreset("id-2", "Solo 2") },
    } as never);
    vi.mocked(daemon.libraryList).mockResolvedValue({
      type: "library_list",
      data: { presets: [], total: 0 },
    } as never);
    const saved = await store.saveDraftAsNew("Solo 2");
    expect(saved).toBe(true);
    expect(daemon.libraryCreate).toHaveBeenCalledWith(
      "Solo 2",
      expect.objectContaining({ dist: expect.objectContaining({ gain: 77 }) }),
    );
    expect(store.libraryEditor).toBeNull();
  });
});

const factoryDevice = {
  model: "ENYA_NEXG_SE",
  firmware: "V0.0.5",
  boot: "V1.0.0",
  app: "V0.0.5",
  captured_at: "2026-01-01T00:00:00Z",
};

function factoryCatalog() {
  return Array.from({ length: 20 }, (_, index) => ({
    bank: Math.floor(index / 5),
    preset: index % 5,
    name: `Factory ${index + 1}`,
  }));
}

function factoryRestore(bank: number, preset: number, name = `Factory ${bank * 5 + preset + 1}`) {
  return {
    type: "factory_restore",
    data: {
      result: {
        bank,
        preset,
        name,
        tone: { dry: { level: 100 } },
        tone_set: { bank, presets: [preset, 0, 0, 0] },
      },
    },
  } as never;
}

function factoryReady(store: PanelStore): void {
  store.connection = "connected";
  store.hardwareVerified = true;
  store.factoryDevice = { ...factoryDevice };
  store.factoryPresets = factoryCatalog();
  store.factoryWritesVerified = true;
  store.factoryLoaded = true;
  store.presets = Array.from({ length: 20 }, (_, index) => ({
    bank: Math.floor(index / 5),
    preset: index % 5,
    name: `Slot ${index + 1}`,
  }));
  store.state = {
    version: {
      device_name: "ENYA_NEXG_SE",
      boot_version: "V1.0.0",
      app_version: "V0.0.5",
      device_version: "V0.0.5",
      run_mode: "Normal",
    },
    active_state: 1,
    tone: {},
  } as never;
}

function quietFactoryRefresh(store: PanelStore): void {
  vi.spyOn(store, "refreshState").mockResolvedValue(undefined);
  vi.spyOn(store, "refreshTone").mockResolvedValue(undefined);
  vi.spyOn(store, "refreshPresets").mockResolvedValue(undefined);
}

describe("panel store factory", () => {
  it("loads the factory list and write readiness", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.factoryPresets).mockResolvedValue({
      type: "factory_presets",
      data: { device: factoryDevice, presets: factoryCatalog(), writes_verified: true },
    } as never);
    await store.refreshFactoryPresets();
    expect(store.factoryDevice?.model).toBe("ENYA_NEXG_SE");
    expect(store.factoryPresets).toHaveLength(20);
    expect(store.factoryWritesVerified).toBe(true);
    expect(store.factoryLoaded).toBe(true);
    expect(store.factoryLoadError).toBeNull();
  });

  it("keeps the old list when a factory refresh fails", async () => {
    const store = new PanelStore();
    factoryReady(store);
    vi.mocked(daemon.factoryPresets).mockResolvedValue({
      type: "error",
      data: { code: "timeout", message: "timed out", details: null },
    } as never);
    await store.refreshFactoryPresets();
    expect(store.factoryPresets).toHaveLength(20);
    expect(store.factoryDevice?.firmware).toBe("V0.0.5");
    expect(store.factoryLoaded).toBe(true);
    expect(store.factoryLoadError).toBeTruthy();
  });

  it("restores one slot and applies the read-back tone", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    store.baselines = { "tone.dry.level": 100 };
    vi.mocked(daemon.factoryRestore).mockResolvedValue(
      factoryRestore(0, 0, "Photo"),
    );
    await store.restoreFactorySlot(0, 0);
    expect(daemon.factoryRestore).toHaveBeenCalledWith(0, 0, true);
    expect((store.state as any).tone.dry.level).toBe(100);
    expect((store.state as any).tone_set).toEqual({ bank: 0, presets: [0, 0, 0, 0] });
    const catalogEntry = store.factoryPresets.find(
      (entry) => entry.bank === 0 && entry.preset === 0,
    );
    expect(catalogEntry?.name).toBe("Factory 1");
    const deviceEntry = store.presets.find((entry) => entry.bank === 0 && entry.preset === 0);
    expect(deviceEntry?.name).toBe("Photo");
    expect(store.baselines).toEqual({});
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 1, total: 1 });
  });

  it("keeps the catalog name when the device normalizes a restore name", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    store.factoryPresets = store.factoryPresets.map((entry) =>
      entry.bank === 2 && entry.preset === 0 ? { ...entry, name: "R&B" } : entry,
    );
    vi.mocked(daemon.factoryRestore).mockResolvedValue(
      factoryRestore(2, 0, "R B"),
    );
    await store.restoreFactorySlot(2, 0);
    const catalogEntry = store.factoryPresets.find(
      (entry) => entry.bank === 2 && entry.preset === 0,
    );
    expect(catalogEntry?.name).toBe("R&B");
    const deviceEntry = store.presets.find((entry) => entry.bank === 2 && entry.preset === 0);
    expect(deviceEntry?.name).toBe("R B");
  });

  it("restores a slot even when state.tone was null", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    store.state = { ...(store.state as any), tone: null } as never;
    vi.mocked(daemon.factoryRestore).mockResolvedValue(factoryRestore(0, 0));
    await store.restoreFactorySlot(0, 0);
    expect((store.state as any).tone.dry.level).toBe(100);
  });

  it("walks a bank in order and reports progress", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    const progress: Array<{ slot: string; name: string; current: number; total: number }> = [];
    const busy: boolean[] = [];
    vi.mocked(daemon.factoryRestore).mockImplementation(async (bank, preset) => {
      const current = store.factoryRestoring!;
      progress.push({
        slot: current.slot,
        name: current.name,
        current: current.current,
        total: current.total,
      });
      busy.push(store.busy);
      return factoryRestore(bank, preset);
    });
    await store.restoreFactoryBank(0);
    expect(daemon.factoryRestore).toHaveBeenCalledTimes(5);
    for (let preset = 0; preset < 5; preset += 1) {
      expect(daemon.factoryRestore).toHaveBeenNthCalledWith(preset + 1, 0, preset, true);
    }
    expect(progress.map((entry) => entry.slot)).toEqual(["1:1", "1:2", "1:3", "1:4", "1:5"]);
    expect(progress.map((entry) => entry.name)).toEqual([
      "Slot 1", "Slot 2", "Slot 3", "Slot 4", "Slot 5",
    ]);
    expect(progress.map((entry) => entry.current)).toEqual([1, 2, 3, 4, 5]);
    expect(progress.every((entry) => entry.total === 5)).toBe(true);
    expect(busy).toEqual([true, true, true, true, true]);
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 5, total: 5 });
  });

  it("walks all 20 in order", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    const slots: string[] = [];
    vi.mocked(daemon.factoryRestore).mockImplementation(async (bank, preset) => {
      slots.push(`${bank}:${preset}`);
      return factoryRestore(bank, preset);
    });
    await store.restoreAllFactory();
    expect(daemon.factoryRestore).toHaveBeenCalledTimes(20);
    expect(slots).toEqual(
      Array.from({ length: 20 }, (_, index) => `${Math.floor(index / 5)}:${index % 5}`),
    );
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 20, total: 20 });
  });

  it("cancels between slots, not during one", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    const first = deferred<never>();
    vi.mocked(daemon.factoryRestore)
      .mockReturnValueOnce(first.promise)
      .mockImplementation(async (bank, preset) => factoryRestore(bank, preset));
    const pending = store.restoreFactoryBank(0);
    await Promise.resolve();
    store.cancelFactoryRestore();
    expect(store.factoryRestoreCancelling).toBe(true);
    expect(store.factoryRestoreCancelled).toBe(false);
    first.resolve(factoryRestore(0, 0));
    await pending;
    expect(daemon.factoryRestore).toHaveBeenCalledTimes(1);
    expect(store.factoryRestoreCancelled).toBe(true);
    expect(store.factoryRestoreCancelling).toBe(false);
    expect(store.factoryOutcome).toEqual({ kind: "cancelled", written: 1, total: 5 });
  });

  it("does not cancel a single-slot restore", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    const first = deferred<never>();
    vi.mocked(daemon.factoryRestore).mockReturnValueOnce(first.promise);
    const pending = store.restoreFactorySlot(0, 0);
    await Promise.resolve();
    store.cancelFactoryRestore();
    expect(store.factoryRestoreCancelling).toBe(false);
    first.resolve(factoryRestore(0, 0));
    await pending;
    expect(store.factoryRestoreCancelled).toBe(false);
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 1, total: 1 });
  });

  it("stops a batch on a slot error and keeps the factory error", async () => {
    const store = new PanelStore();
    factoryReady(store);
    vi.mocked(daemon.factoryRestore)
      .mockResolvedValueOnce(factoryRestore(0, 0))
      .mockResolvedValueOnce({
        type: "error",
        data: {
          code: "effect_not_applied",
          message: "effect not applied",
          details: {
            type: "tone_block",
            data: { block: "comp", reason: "mismatch" },
          },
        },
      } as never);
    const refreshError = {
      type: "error",
      data: { code: "unavailable", message: "read failed", details: null },
    } as never;
    vi.mocked(daemon.state).mockResolvedValue(refreshError);
    vi.mocked(daemon.tone).mockResolvedValue(refreshError);
    vi.mocked(daemon.presets).mockResolvedValue(refreshError);
    await store.restoreFactoryBank(0);
    expect(daemon.factoryRestore).toHaveBeenCalledTimes(2);
    expect(store.factoryFailedSlot).toBe("1:2");
    expect(store.factoryErrorActive).toBe(true);
    expect(store.errorCode).toBe("effect_not_applied");
    expect(store.factoryErrorText).toContain("Restore stopped at");
    expect(store.factoryErrorText).toContain("Compressor");
    expect(store.libraryErrorText).toBeNull();
  });

  it("does not show a library push error as a factory restore error", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    vi.spyOn(store, "refreshLibrary").mockResolvedValue(undefined);
    store.libraryAvailable = true;
    vi.mocked(daemon.presetPush).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: {
          type: "tone_block",
          data: { block: "comp", reason: "mismatch" },
        },
      },
    } as never);
    await store.pushPreset("preset-1", 0, 0);
    expect(store.errorCode).toBe("effect_not_applied");
    expect(store.factoryErrorActive).toBe(false);
    expect(store.factoryFailedSlot).toBeNull();
    expect(store.errorText).toContain("Push stopped at");
  });

  it("does not show a factory list load failure as a restore error", async () => {
    const store = new PanelStore();
    vi.mocked(daemon.factoryPresets).mockResolvedValue({
      type: "error",
      data: { code: "timeout", message: "timed out", details: null },
    } as never);
    await store.refreshFactoryPresets();
    expect(store.factoryLoadError).toBeTruthy();
    expect(store.factoryErrorActive).toBe(false);
    expect(store.factoryFailedSlot).toBeNull();
    expect(store.factoryOutcome).toBeNull();
  });

  it("clears stale restore state after a successful factory load", async () => {
    const store = new PanelStore();
    factoryReady(store);
    store.factoryFailedSlot = "1:2";
    store.factoryOutcome = { kind: "wrote", written: 5, total: 5 };
    store.factoryErrorActive = true;
    vi.mocked(daemon.factoryPresets).mockResolvedValue({
      type: "factory_presets",
      data: { device: factoryDevice, presets: factoryCatalog(), writes_verified: true },
    } as never);
    await store.refreshFactoryPresets();
    expect(store.factoryFailedSlot).toBeNull();
    expect(store.factoryOutcome).toBeNull();
    expect(store.factoryErrorActive).toBe(false);
  });

  it("clears the previous restore failure when a new batch starts", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    store.factoryFailedSlot = "1:2";
    store.factoryOutcome = { kind: "wrote", written: 5, total: 5 };
    store.factoryErrorActive = true;
    vi.mocked(daemon.factoryRestore).mockResolvedValue(factoryRestore(0, 0));
    await store.restoreFactorySlot(0, 0);
    expect(store.factoryFailedSlot).toBeNull();
    expect(store.factoryErrorActive).toBe(false);
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 1, total: 1 });
  });

  it("marks a transport failure during a restore as a factory error", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    vi.mocked(daemon.factoryRestore).mockRejectedValue(new Error("socket closed"));
    await store.restoreFactorySlot(0, 0);
    expect(store.factoryFailedSlot).toBe("1:1");
    expect(store.factoryErrorActive).toBe(true);
    expect(store.factoryRestoreErrorVisible).toBe(true);
  });

  it("hides a stale restore failure after a later library error", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    vi.spyOn(store, "refreshLibrary").mockResolvedValue(undefined);
    store.libraryAvailable = true;
    vi.mocked(daemon.factoryRestore).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: {
          type: "tone_block",
          data: { block: "comp", reason: "mismatch" },
        },
      },
    } as never);
    await store.restoreFactorySlot(0, 0);
    expect(store.factoryFailedSlot).toBe("1:1");
    expect(store.factoryRestoreErrorVisible).toBe(true);

    vi.mocked(daemon.presetPush).mockResolvedValue({
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: {
          type: "tone_block",
          data: { block: "dist", reason: "mismatch" },
        },
      },
    } as never);
    await store.pushPreset("preset-1", 0, 0);
    expect(store.factoryFailedSlot).toBeNull();
    expect(store.factoryErrorActive).toBe(false);
    expect(store.factoryRestoreErrorVisible).toBe(false);
    expect(store.errorText).toContain("Push stopped at");
  });

  it("keeps a non-busy block reason after a completed restore", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    vi.mocked(daemon.factoryRestore).mockResolvedValue(factoryRestore(0, 0));
    await store.restoreFactorySlot(0, 0);
    expect(store.factoryOutcome).toEqual({ kind: "wrote", written: 1, total: 1 });
    store.connection = "offline";
    expect(store.factoryBlockReason).toBe("not_connected");
  });

  it("reports state_missing instead of inactive", () => {
    const store = new PanelStore();
    factoryReady(store);
    store.state = { ...(store.state as any), active_state: null } as never;
    expect(store.factoryBlockReason).toBe("state_missing");
  });

  it("reports not_loaded before the catalog arrives", () => {
    const store = new PanelStore();
    factoryReady(store);
    store.factoryLoaded = false;
    store.factoryDevice = null;
    expect(store.factoryBlockReason).toBe("not_loaded");
  });

  it("does not crash when a connected store has no factory device yet", () => {
    const store = new PanelStore();
    factoryReady(store);
    store.factoryDevice = null;
    store.factoryLoaded = false;
    expect(store.factoryDeviceMatches).toBe(false);
    expect(store.factoryBlockReason).toBe("not_loaded");
  });

  it("reports device_mismatch for a different model or firmware", () => {
    const store = new PanelStore();
    factoryReady(store);
    store.factoryDevice = { ...factoryDevice, model: "ENYA_NEXG2" };
    expect(store.factoryBlockReason).toBe("device_mismatch");
    store.factoryDevice = { ...factoryDevice, firmware: "V0.0.6" };
    expect(store.factoryBlockReason).toBe("device_mismatch");
    store.factoryDevice = { ...factoryDevice };
    expect(store.factoryBlockReason).toBeNull();
  });

  it("reports writes_unverified when writes_verified is false", () => {
    const store = new PanelStore();
    factoryReady(store);
    store.factoryWritesVerified = false;
    expect(store.factoryBlockReason).toBe("writes_unverified");
  });

  it("renders factory errors with the factory context", () => {
    const response = {
      type: "error",
      data: {
        code: "effect_not_applied",
        message: "effect not applied",
        details: { type: "tone_block", data: { block: "comp", reason: "mismatch" } },
      },
    } as never;
    expect(errorText(response, "factory")).toContain("Restore stopped at");
    expect(errorText(response)).toContain("Push stopped at");
    expect(errorText(response, "library")).toBe(errorText(response));
  });

  it("renders the timeout warning with the still-writing text", () => {
    const response = {
      type: "error",
      data: { code: "timeout", message: "timed out", details: null },
    } as never;
    const text = errorText(response, "factory");
    expect(text).toBe(
      "The guitar did not answer in time. The daemon may still be writing this slot; wait and rerun.",
    );
    expect(errorText(response)).toBe(labelFor("error.timeout"));
  });

  it("renders the transfer-in-progress warning", () => {
    const response = {
      type: "error",
      data: {
        code: "library",
        message: "busy",
        details: { type: "reason", data: { reason: "library.transfer_in_progress" } },
      },
    } as never;
    expect(errorText(response, "factory")).toBe(
      "The daemon is still writing the previous slot; wait and rerun.",
    );
    expect(errorText(response)).toBe(labelFor("library.transfer_in_progress"));
  });

  it("does not set libraryErrorText for a factory library error", async () => {
    const store = new PanelStore();
    factoryReady(store);
    quietFactoryRefresh(store);
    store.libraryAvailable = true;
    store.libraryErrorText = null;
    vi.mocked(daemon.factoryRestore).mockResolvedValue({
      type: "error",
      data: {
        code: "library",
        message: "file locked",
        details: { type: "reason", data: { reason: "library.unavailable" } },
      },
    } as never);
    await store.restoreFactorySlot(0, 0);
    expect(store.factoryErrorText).toBe(labelFor("library.unavailable"));
    expect(store.libraryErrorText).toBeNull();
    expect(store.libraryAvailable).toBe(true);
  });
});
