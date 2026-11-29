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
  presetPull: vi.fn(),
  presetPush: vi.fn(),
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
