import { describe, expect, it, vi } from "vitest";
import { formatBpm, parseBpm } from "./bpm";
import { PanelStore } from "./store.svelte";

vi.mock("./daemon", () => ({
  setCapability: vi.fn(async () => ({
    type: "value",
    data: { value: { type: "integer", data: 5 } },
  })),
}));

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
