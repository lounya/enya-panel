import type { CapabilityKind } from "./api/CapabilityKind";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { CapabilityView } from "./api/CapabilityView";
import type { ToneState } from "./api/ToneState";
import { getPath } from "./state_paths";

export type InvalidToneField = {
  path: string;
  capabilityId: string;
  reason: "missing" | "range" | "enum";
};

export function cloneTone(tone: ToneState): ToneState {
  return structuredClone(tone);
}

export function setTonePath(state: unknown, path: string, value: number): boolean {
  const segments = path.split(".");
  let current: unknown = state;
  for (const segment of segments.slice(0, -1)) {
    if (current === null || typeof current !== "object") {
      return false;
    }
    const next = (current as Record<string, unknown>)[segment];
    if (next === undefined || next === null) {
      return false;
    }
    current = next;
  }
  if (current === null || typeof current !== "object") {
    return false;
  }
  const last = segments[segments.length - 1];
  if (!(last in current)) {
    return false;
  }
  (current as Record<string, unknown>)[last] = value;
  return true;
}

export function isToneDirty(initial: ToneState, draft: ToneState): boolean {
  return JSON.stringify(initial) !== JSON.stringify(draft);
}

export function sliderOutOfRange(
  kind: { min: number; max: number },
  value: number | null,
): boolean {
  return value !== null && (value < kind.min || value > kind.max);
}

export function parseRangeInput(
  raw: string,
  min: number,
  max: number,
): number | null {
  const text = raw.trim();
  if (!/^-?\d+$/.test(text)) {
    return null;
  }
  const value = Number(text);
  if (!Number.isInteger(value) || value < min || value > max) {
    return null;
  }
  return value;
}

export function controlValueForTone(
  kind: CapabilityKind,
  value: CapabilityValue,
): number | null {
  if (kind.kind === "slider" && value.type === "integer") {
    return value.data;
  }
  if (kind.kind === "toggle" && value.type === "boolean") {
    return value.data ? 1 : 0;
  }
  if (kind.kind === "enum" && value.type === "text") {
    if (value.data.trim() === "") {
      return null;
    }
    const number = Number(value.data);
    return Number.isInteger(number) ? number : null;
  }
  return null;
}

export function fxParamApplicable(kind: number | null, param: string): boolean {
  switch (param) {
    case "pre_delay":
    case "level":
      return kind === 0;
    case "range":
    case "mix":
      return kind === 3;
    default:
      return true;
  }
}

export function fxFieldVisible(kind: number | null, param: string): boolean {
  if (kind === null) {
    // Tone.svelte only shows switch and type while the effect type is unknown
    return param === "switch" || param === "type";
  }
  return fxParamApplicable(kind, param);
}

export function invalidToneFields(
  capabilities: CapabilityView[],
  tone: ToneState,
): InvalidToneField[] {
  const wrapper = { tone };
  const fxKind = tone.fx?.type ?? null;
  const invalid: InvalidToneField[] = [];
  for (const view of capabilities) {
    const kind = view.capability.kind;
    if (kind.kind !== "slider" && kind.kind !== "toggle" && kind.kind !== "enum") {
      continue;
    }
    if (view.capability.read_only) {
      continue;
    }
    const id = view.capability.id;
    if (!id.startsWith("tone.") || id.startsWith("tone.eq.clone")) {
      continue;
    }
    const path = view.required_state_paths[0];
    if (!path) {
      continue;
    }
    if (id.startsWith("tone.effects.fx.")) {
      const param = id.slice("tone.effects.fx.".length);
      if (!fxParamApplicable(fxKind, param)) {
        continue;
      }
    }
    const value = getPath(wrapper, path);
    if (value === undefined || value === null) {
      invalid.push({ path, capabilityId: id, reason: "missing" });
      continue;
    }
    if (kind.kind === "slider") {
      if (
        typeof value !== "number" ||
        !Number.isInteger(value) ||
        value < kind.min ||
        value > kind.max ||
        (kind.step > 0 && (value - kind.min) % kind.step !== 0)
      ) {
        invalid.push({ path, capabilityId: id, reason: "range" });
      }
    } else if (kind.kind === "toggle") {
      if (value !== 0 && value !== 1) {
        invalid.push({ path, capabilityId: id, reason: "range" });
      }
    } else if (
      typeof value !== "number" ||
      !kind.options.some((option) => option.value === String(value))
    ) {
      invalid.push({ path, capabilityId: id, reason: "enum" });
    }
  }
  return invalid;
}
