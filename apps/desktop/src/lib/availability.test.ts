import { describe, expect, it } from "vitest";
import type { ActionView } from "./api/ActionView";
import type { CapabilityView } from "./api/CapabilityView";
import { actionAvailability, capabilityAvailability, groupChildren } from "./availability";

const action = {
  command: "set_sound_console",
  effect_verified: true,
  safety: "state_changing",
  required_state_paths: ["mixer.channels.line_out"],
} satisfies ActionView;
const fullState: Record<string, unknown> = { mixer: { switch: 1, type: 2, gt_in: 3, channels: { line_out: 50, line_in: 60, otg: 70, mic: 80, hp: 90, bt: 40, gt: 30 } } };
const readView = {
  capability: {
    id: "device.battery",
    kind: { kind: "readout", format: "integer" },
    binding: { kind: "readout", state_path: "global.battery" },
    label_key: "capability.device.battery",
    visible_when: "always",
    read_only: true,
    safety: "safe",
    default: null,
  },
  required_state_paths: ["global.battery"],
  actions: { set: null, select: null, rename: null },
} satisfies CapabilityView;

describe("action availability", () => {
  it("requires a verified profile", () => {
    expect(actionAvailability(action, false, fullState, []).reason).toBe("profile_unverified");
  });
  it("requires the state paths", () => {
    expect(actionAvailability(action, true, { mixer: { switch: 1, type: 2, gt_in: 3, channels: null } }, []).reason).toBe("state_missing");
  });
  it("requires a verified effect", () => {
    expect(actionAvailability({ ...action, effect_verified: false }, true, fullState, []).reason).toBe("effect_unverified");
  });
  it("reports a missing command", () => {
    expect(actionAvailability({ ...action, command: null }, true, fullState, []).reason).toBe("command_missing");
  });
  it("disables preset selection while the guitar is inactive", () => {
    const select = {
      command: "set_tone_set",
      effect_verified: true,
      safety: "state_changing",
      required_state_paths: ["active_state", "tone_set.bank", "tone_set.presets"],
    } satisfies ActionView;
    expect(actionAvailability(select, true, { active_state: 0, tone_set: { bank: 0, presets: [0, 0, 2, 0] } }, []).reason).toBe("inactive");
    expect(actionAvailability(select, true, { active_state: 1, tone_set: { bank: 0, presets: [0, 0, 2, 0] } }, []).available).toBe(true);
  });
});

describe("capability availability", () => {
  it("keeps reads available on an unverified profile", () => {
    expect(capabilityAvailability(readView, false, { global: { battery: 75 } }, []).available).toBe(true);
  });
  it("disables reads when the state path is missing", () => {
    expect(capabilityAvailability(readView, true, { global: null }, []).reason).toBe("state_missing");
  });
});

function toneView(id: string): CapabilityView {
  return {
    capability: {
      id: id,
      kind: { kind: "slider", min: 0, max: 100, step: 1, unit: null },
      label_key: "test",
      binding: { kind: "readout", state_path: "tone.dist.gain" },
      visible_when: "always",
      read_only: false,
      safety: "state_changing",
      default: null,
    },
    required_state_paths: ["tone.dist.gain"],
    actions: { set: null, select: null, rename: null },
  } as unknown as CapabilityView;
}

describe("tone control availability", () => {
  it("disables a tone control when its state path is missing", () => {
    const view = toneView("tone.effects.dist.gain");
    const result = capabilityAvailability(view, true, { tone: null }, []);
    expect(result).toEqual({ available: false, reason: "state_missing" });
  });
});

describe("grouping", () => {
  const groupView = (id: string, children: string[]): CapabilityView => ({
    capability: {
      id, kind: { kind: "group" }, binding: { kind: "group", children },
      label_key: `capability.${id}`, visible_when: "always", read_only: true, safety: "safe", default: null,
    },
    required_state_paths: [],
    actions: { set: null, select: null, rename: null },
  });
  const leafView = (id: string): CapabilityView => ({
    capability: {
      id, kind: { kind: "readout", format: "text" }, binding: { kind: "readout", state_path: id },
      label_key: `capability.${id}`, visible_when: "always", read_only: true, safety: "safe", default: null,
    },
    required_state_paths: [id],
    actions: { set: null, select: null, rename: null },
  });

  it("resolves the three groups from the manifest", () => {
    const views = [
      groupView("device", ["device.battery"]),
      groupView("settings", ["settings.master_volume"]),
      groupView("mixer", ["mixer.line_out"]),
      leafView("device.battery"),
      leafView("settings.master_volume"),
      leafView("mixer.line_out"),
    ];
    expect(groupChildren(views, "device").map((view) => view.capability.id)).toEqual(["device.battery"]);
    expect(groupChildren(views, "settings").map((view) => view.capability.id)).toEqual(["settings.master_volume"]);
    expect(groupChildren(views, "mixer").map((view) => view.capability.id)).toEqual(["mixer.line_out"]);
  });
});
