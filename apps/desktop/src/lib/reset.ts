import type { CapabilityKind } from "./api/CapabilityKind";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { CapabilityView } from "./api/CapabilityView";

export type ResetTarget = { value: number; source: "default" | "baseline" };

type ScalarKind =
  | { kind: "slider"; min: number; max: number; step: number; unit: string | null }
  | { kind: "toggle" }
  | { kind: "enum"; options: { value: string }[] };

function scalarKind(kind: CapabilityKind): ScalarKind | null {
  switch (kind.kind) {
    case "slider":
    case "toggle":
    case "enum":
      return kind;
    default:
      return null;
  }
}

function validValue(kind: ScalarKind, value: number): boolean {
  switch (kind.kind) {
    case "slider":
      return (
        kind.step > 0 &&
        value >= kind.min &&
        value <= kind.max &&
        (value - kind.min) % kind.step === 0
      );
    case "toggle":
      return value === 0 || value === 1;
    case "enum":
      return kind.options.some((option) => option.value === String(value));
  }
}

export function resetTarget(
  view: CapabilityView,
  baseline: number | undefined,
): ResetTarget | null {
  const kind = scalarKind(view.capability.kind);
  if (kind === null) {
    return null;
  }
  if (view.capability.read_only) {
    return null;
  }
  if (view.actions.set === null || view.actions.set.command === null) {
    return null;
  }
  const documented = view.capability.default;
  // old daemons omit the field, so undefined counts as absent
  if (documented != null && validValue(kind, documented)) {
    return { value: documented, source: "default" };
  }
  if (baseline !== undefined && validValue(kind, baseline)) {
    return { value: baseline, source: "baseline" };
  }
  return null;
}

export function resetValue(view: CapabilityView, value: number): CapabilityValue {
  switch (view.capability.kind.kind) {
    case "toggle":
      return { type: "boolean", data: value !== 0 };
    case "enum":
      return { type: "text", data: String(value) };
    default:
      return { type: "integer", data: value };
  }
}
