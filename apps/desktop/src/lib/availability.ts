import type { ActionView } from "./api/ActionView";
import type { CapabilityView } from "./api/CapabilityView";
import type { StateIssue } from "./api/StateIssue";
import { getPath, statePathsAvailable } from "./state_paths";

export type AvailabilityReason =
  | "command_missing"
  | "profile_unverified"
  | "effect_unverified"
  | "state_missing"
  | "inactive"
  | "read_only"
  | "unsupported";

export type AvailabilityResult = { available: boolean; reason?: AvailabilityReason };

const AVAILABLE: AvailabilityResult = { available: true };

function unavailable(reason: AvailabilityReason): AvailabilityResult {
  return { available: false, reason };
}

export function actionAvailability(
  action: ActionView,
  hardwareVerified: boolean,
  state: unknown,
  missing: StateIssue[],
): AvailabilityResult {
  if (action.command === null) {
    return unavailable("command_missing");
  }
  if (!hardwareVerified) {
    return unavailable("profile_unverified");
  }
  if (!action.effect_verified) {
    return unavailable("effect_unverified");
  }
  if (!statePathsAvailable(state, missing, action.required_state_paths)) {
    return unavailable("state_missing");
  }
  if (action.command === "set_tone_set" && getPath(state, "active_state") !== 1) {
    return unavailable("inactive");
  }
  return AVAILABLE;
}

export function capabilityAvailability(
  view: CapabilityView,
  hardwareVerified: boolean,
  state: unknown,
  missing: StateIssue[],
): AvailabilityResult {
  if (view.capability.kind.kind === "group") {
    return AVAILABLE;
  }
  if (view.capability.read_only || view.actions.set === null) {
    return statePathsAvailable(state, missing, view.required_state_paths)
      ? AVAILABLE
      : unavailable("state_missing");
  }
  return actionAvailability(view.actions.set, hardwareVerified, state, missing);
}

export function groupChildren(views: CapabilityView[], id: string): CapabilityView[] {
  const group = views.find((view) => view.capability.id === id);
  if (!group || group.capability.binding.kind !== "group") {
    return [];
  }
  return group.capability.binding.children
    .map((child) => views.find((view) => view.capability.id === child))
    .filter((view): view is CapabilityView => view !== undefined);
}
