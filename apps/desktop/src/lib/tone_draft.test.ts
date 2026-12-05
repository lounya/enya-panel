import { describe, expect, it } from "vitest";
import type { CapabilityView } from "./api/CapabilityView";
import type { ToneState } from "./api/ToneState";
import {
  cloneTone,
  controlValueForTone,
  fxFieldVisible,
  fxParamApplicable,
  invalidToneFields,
  isToneDirty,
  parseRangeInput,
  setTonePath,
  sliderOutOfRange,
} from "./tone_draft";

function tone(): ToneState {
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
  };
}

function slider(id: string, path: string, min = 0, max = 100): CapabilityView {
  return {
    capability: {
      id,
      kind: { kind: "slider", min, max, step: 1, unit: null },
      label_key: `capability.${id}`,
      read_only: false,
      binding: { kind: "scalar", state_path: path, param: "level", set: null },
      default: null,
      safety: "state_changing",
      visible_when: "always",
    },
    required_state_paths: [path],
    actions: { set: null, select: null, rename: null },
  } as unknown as CapabilityView;
}

describe("tone draft helpers", () => {
  it("writes nested fields and array items without creating missing paths", () => {
    const state = { tone: tone() };
    expect(setTonePath(state, "tone.guitar_eq.bands.0", 7)).toBe(true);
    expect(state.tone.guitar_eq!.bands[0]).toBe(7);
    expect(setTonePath(state, "tone.missing.value", 1)).toBe(false);
    expect(setTonePath(state, "tone.guitar_eq.missing", 1)).toBe(false);
  });

  it("compares tones deeply", () => {
    const initial = tone();
    const draft = cloneTone(initial);
    expect(isToneDirty(initial, draft)).toBe(false);
    draft.dist!.gain = 56;
    expect(isToneDirty(initial, draft)).toBe(true);
  });

  it("converts capability values to stored tone numbers", () => {
    expect(controlValueForTone({ kind: "slider", min: 0, max: 100, step: 1, unit: null }, { type: "integer", data: 42 })).toBe(42);
    expect(controlValueForTone({ kind: "toggle" }, { type: "boolean", data: true })).toBe(1);
    expect(controlValueForTone({ kind: "enum", options: [{ value: "3", label_key: "x" }] }, { type: "text", data: "3" })).toBe(3);
    expect(controlValueForTone({ kind: "enum", options: [] }, { type: "text", data: "x" })).toBeNull();
    expect(controlValueForTone({ kind: "enum", options: [] }, { type: "text", data: "" })).toBeNull();
  });

  it("matches the daemon FX applicability rules", () => {
    expect(fxParamApplicable(0, "pre_delay")).toBe(true);
    expect(fxParamApplicable(0, "level")).toBe(true);
    expect(fxParamApplicable(1, "pre_delay")).toBe(false);
    expect(fxParamApplicable(3, "level")).toBe(false);
    expect(fxParamApplicable(3, "range")).toBe(true);
    expect(fxParamApplicable(0, "range")).toBe(false);
    expect(fxParamApplicable(2, "mix")).toBe(false);
    expect(fxParamApplicable(null, "rate")).toBe(true);
    expect(fxParamApplicable(null, "pre_delay")).toBe(false);
    expect(fxParamApplicable(null, "switch")).toBe(true);
    expect(fxParamApplicable(0, "switch")).toBe(true);
  });

  it("hides FX value fields while the effect type is unknown", () => {
    expect(fxFieldVisible(null, "rate")).toBe(false);
    expect(fxFieldVisible(null, "pre_delay")).toBe(false);
    expect(fxFieldVisible(null, "switch")).toBe(true);
    expect(fxFieldVisible(null, "type")).toBe(true);
    expect(fxFieldVisible(0, "pre_delay")).toBe(true);
    expect(fxFieldVisible(0, "range")).toBe(false);
  });

  it("reports invalid fields and ignores hidden FX fields", () => {
    const capabilities = [
      slider("tone.effects.dist.gain", "tone.dist.gain"),
      slider("tone.effects.fx.range", "tone.fx.range"),
      slider("mixer.guitar.volume", "mixer.guitar.volume"),
    ];
    const draft = tone();
    draft.dist!.gain = 999;
    draft.fx!.range = 999;
    expect(invalidToneFields(capabilities, draft)).toEqual([
      { path: "tone.dist.gain", capabilityId: "tone.effects.dist.gain", reason: "range" },
    ]);
  });

  it("treats 175 as out of range for a 0..100 slider", () => {
    expect(sliderOutOfRange({ min: 0, max: 100 }, 175)).toBe(true);
    expect(sliderOutOfRange({ min: 0, max: 100 }, 100)).toBe(false);
  });

  it("accepts only integer values inside the slider range", () => {
    expect(parseRangeInput("175", 0, 100)).toBeNull();
    expect(parseRangeInput("100", 0, 100)).toBe(100);
    expect(parseRangeInput("", 0, 100)).toBeNull();
    expect(parseRangeInput("50.5", 0, 100)).toBeNull();
  });
});
