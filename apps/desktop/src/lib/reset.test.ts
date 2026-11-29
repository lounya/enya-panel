import { describe, expect, it } from "vitest";
import type { CommandId } from "./api/CommandId";
import type { CapabilityView } from "./api/CapabilityView";
import { resetTarget, resetValue } from "./reset";

const base = {
  capability: {
    id: "tone.dist.gain",
    kind: { kind: "slider", min: 0, max: 24, step: 1, unit: null as string | null },
    label_key: "capability.tone.dist.gain",
    binding: { kind: "scalar", state_path: "tone.dist.gain", param: "gain", set: null },
    visible_when: "always",
    read_only: false,
    safety: "state_changing",
    default: 12 as number | null,
  },
  required_state_paths: ["tone.dist.gain"],
  actions: {
    set: {
      command: "set_dist" as CommandId | null,
      effect_verified: true,
      safety: "state_changing",
      required_state_paths: ["tone.dist.gain"],
    },
    select: null,
    rename: null,
  },
};

function view(
  overrides: {
    capability?: Record<string, unknown>;
    kind?: Record<string, unknown>;
    actions?: Record<string, unknown>;
  } = {},
): CapabilityView {
  return {
    capability: {
      ...base.capability,
      ...overrides.capability,
      kind: { ...base.capability.kind, ...overrides.kind },
    },
    required_state_paths: base.required_state_paths,
    actions: { ...base.actions, ...overrides.actions },
  } as unknown as CapabilityView;
}

describe("resetTarget", () => {
  it("prefers the documented default over the baseline", () => {
    const target = view({ kind: { min: 0, max: 100 }, capability: { default: 60 } });
    expect(resetTarget(target, 80)).toEqual({ value: 60, source: "default" });
  });

  it("falls back to the baseline", () => {
    const target = view({ kind: { min: 0, max: 100 }, capability: { default: null } });
    expect(resetTarget(target, 30)).toEqual({ value: 30, source: "baseline" });
  });

  it("has no target without a default or baseline", () => {
    const target = view({ capability: { default: null } });
    expect(resetTarget(target, undefined)).toBeNull();
  });

  it("has no target for a read-only view", () => {
    expect(resetTarget(view({ capability: { read_only: true } }), undefined)).toBeNull();
  });

  it("has no target when actions.set is null", () => {
    expect(resetTarget(view({ actions: { set: null } }), undefined)).toBeNull();
  });

  it("has no target when actions.set.command is null", () => {
    const target = view({ actions: { set: { ...base.actions.set, command: null } } });
    expect(resetTarget(target, undefined)).toBeNull();
  });

  it("rejects a baseline outside the enum options", () => {
    const target = view({
      kind: { kind: "enum", options: [{ value: "0" }, { value: "30" }, { value: "60" }] },
      capability: { default: null },
    });
    expect(resetTarget(target, 45)).toBeNull();
  });

  it("rejects a baseline outside the slider range", () => {
    const target = view({ kind: { min: 0, max: 24 }, capability: { default: null } });
    expect(resetTarget(target, 25)).toBeNull();
  });

  it("ignores an invalid default and uses a valid baseline", () => {
    const target = view({ kind: { min: 0, max: 24 }, capability: { default: 25 } });
    expect(resetTarget(target, 12)).toEqual({ value: 12, source: "baseline" });
  });

  it("ignores an invalid default without a baseline", () => {
    const target = view({ kind: { min: 0, max: 24 }, capability: { default: 25 } });
    expect(resetTarget(target, undefined)).toBeNull();
  });
});

describe("resetValue", () => {
  it("builds typed values", () => {
    const slider = view({ capability: { default: 12 } });
    expect(resetValue(slider, 12)).toEqual({ type: "integer", data: 12 });

    const toggle = view({ kind: { kind: "toggle" } });
    expect(resetValue(toggle, 1)).toEqual({ type: "boolean", data: true });
    expect(resetValue(toggle, 0)).toEqual({ type: "boolean", data: false });

    const enumView = view({ kind: { kind: "enum", options: [{ value: "0" }, { value: "60" }] } });
    expect(resetValue(enumView, 60)).toEqual({ type: "text", data: "60" });
  });
});
