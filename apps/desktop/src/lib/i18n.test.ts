import { describe, expect, it } from "vitest";
import en from "../../messages/en.json";
import ru from "../../messages/ru.json";
import { labelFor } from "./i18n";

const capabilityIds = [
  "device", "device.battery", "device.firmware", "device.boot_version", "device.app_version", "device.name", "device.run_mode", "device.id", "device.level", "device.active_state", "device.reset_status", "device.wireless_fs", "device.wireless_mic",
  "settings", "settings.master_volume", "settings.screen_light", "settings.auto_close_time", "settings.language", "settings.tuner_sound",
  "mixer", "mixer.switch", "mixer.line_out", "mixer.line_in", "mixer.otg", "mixer.mic", "mixer.hp", "mixer.bt", "mixer.gt",
  "preset.grid",
];

const reasonIds = [
  "command_missing", "profile_unverified", "effect_unverified", "state_missing", "inactive", "read_only", "unsupported",
];

const required = [
  "app_title", "nav_connect", "nav_device", "nav_mixer", "nav_presets",
  ...capabilityIds.map((id) => `capability.${id}`),
  ...reasonIds.map((id) => `reason.${id}`),
];

describe("i18n catalogs", () => {
  it("contain every required key", () => {
    for (const key of required) {
      expect(Object.hasOwn(en, key)).toBe(true);
      expect(Object.hasOwn(ru, key)).toBe(true);
    }
  });
  it("falls back to the capability id for a missing key", () => {
    expect(labelFor("device.unknown")).toBe("device.unknown");
  });
});
