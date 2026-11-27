import { describe, expect, it } from "vitest";
import { PanelStore } from "./store.svelte";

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
