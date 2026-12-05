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

const toneToolsLabels = [
  "capability.tone", "capability.tone.eq",
  "capability.tone.eq.guitar", "capability.tone.eq.voice", "capability.tone.eq.bluetooth", "capability.tone.eq.voice_reverb",
  "capability.tone.effects",
  "capability.tone.comp", "capability.tone.dist", "capability.tone.octave", "capability.tone.fx", "capability.tone.dry", "capability.tone.delay", "capability.tone.reverb",
  "capability.tone.eq.band0", "capability.tone.eq.band1", "capability.tone.eq.band2", "capability.tone.eq.band3", "capability.tone.eq.band4",
  "capability.tone.eq.band5", "capability.tone.eq.band6", "capability.tone.eq.band7", "capability.tone.eq.band8", "capability.tone.eq.band9",
  "capability.tone.eq.guitar.switch", "capability.tone.eq.guitar.type", "capability.tone.eq.guitar.level",
  "capability.tone.eq.voice.switch", "capability.tone.eq.voice.type", "capability.tone.eq.voice.level",
  "capability.tone.eq.bluetooth.switch", "capability.tone.eq.bluetooth.type", "capability.tone.eq.bluetooth.level",
  "capability.tone.eq.voice_reverb.switch", "capability.tone.eq.voice_reverb.type", "capability.tone.eq.voice_reverb.level",
  "capability.tone.comp.switch", "capability.tone.comp.attack", "capability.tone.comp.release", "capability.tone.comp.level", "capability.tone.comp.ratio", "capability.tone.comp.threshold",
  "capability.tone.dist.switch", "capability.tone.dist.level", "capability.tone.dist.gain", "capability.tone.dist.tone", "capability.tone.dist.mix",
  "capability.tone.octave.switch", "capability.tone.octave.dry", "capability.tone.octave.wet",
  "capability.tone.fx.switch", "capability.tone.fx.type", "capability.tone.fx.pre_delay", "capability.tone.fx.level", "capability.tone.fx.rate", "capability.tone.fx.depth", "capability.tone.fx.range", "capability.tone.fx.mix",
  "capability.tone.fx.type.0", "capability.tone.fx.type.1", "capability.tone.fx.type.2", "capability.tone.fx.type.3",
  "capability.tone.dry.switch", "capability.tone.dry.level",
  "capability.tone.delay.switch", "capability.tone.delay.type", "capability.tone.delay.time", "capability.tone.delay.feedback", "capability.tone.delay.level",
  "capability.tone.delay.type.0", "capability.tone.delay.type.1",
  "capability.tone.reverb.switch", "capability.tone.reverb.type", "capability.tone.reverb.decay", "capability.tone.reverb.pre_delay", "capability.tone.reverb.lp", "capability.tone.reverb.hp", "capability.tone.reverb.level",
  "capability.tone.reverb.type.0", "capability.tone.reverb.type.1",
  "capability.tools", "capability.tools.drum", "capability.tools.loop",
  "capability.tools.drum_follow", "capability.tools.drum_switch", "capability.tools.drum_style", "capability.tools.drum_volume",
  "capability.tools.bpm", "capability.tools.loop_volume",
  ...Array.from({ length: 44 }, (_, index) => `capability.tools.drum_style.${index}`),
];

const settingsLabels = [
  "nav_settings", "settings_title", "settings_missing", "settings_wireless", "settings_device_info",
  "capability.global", "capability.global.master_volume", "capability.global.screen_light",
  "capability.global.auto_close_time", "capability.global.language", "capability.global.tuner_sound",
  "capability.global.auto_close_time.0", "capability.global.auto_close_time.30",
  "capability.global.auto_close_time.60", "capability.global.auto_close_time.120",
  "capability.global.language.0", "capability.global.language.1",
  "capability.global.tuner_sound.0", "capability.global.tuner_sound.1", "capability.global.tuner_sound.2",
  "capability.lamp", "capability.lamp.mode", "capability.lamp.red", "capability.lamp.green", "capability.lamp.blue",
  "capability.lamp.mode.0", "capability.lamp.mode.1", "capability.lamp.mode.2", "capability.lamp.mode.3", "capability.lamp.mode.4",
];

const reasonIds = [
  "command_missing", "profile_unverified", "effect_unverified", "state_missing", "inactive", "read_only", "unsupported",
];

const errorCodes = [
  "version_mismatch", "not_connected", "device_not_found", "unknown_path",
  "invalid_argument", "transport", "timeout", "unsupported",
  "confirmation_required", "effect_not_applied", "unavailable", "internal",
];

const errorReasons = [
  "effect_verified", "snapshot_timeout", "link_busy", "daemon_connection_lost",
  "device_identity", "hardware_verified", "tone_mode", "state_missing",
  "command_missing", "read_only", "resync", "ambiguous_read_back",
  "not_applicable", "set_missing", "connected", "connecting", "active_state",
  "preset.grid.select", "preset.grid.rename",
  "factory_device_mismatch", "read_only_type_mismatch", "factory_catalog_invalid",
];

const gattCacheKeys = [
  "error.gatt_cache.missing",
  "error.gatt_cache.characteristic",
  "error.gatt_cache.property",
];

const libraryLabels = [
  "library_title",
  "library_empty_no_pull", "library_empty_pull", "library_loading",
  "library_retry", "library_new_preset", "library_edit",
  "library_pull", "library_pull_confirm",
  "library_pull_confirm_active", "library_push", "library_push_to",
  "library_push_confirm", "library_push_failed", "library_push_rename_failed",
  "library_rename",
  "library_copy", "library_delete", "library_import", "library_export",
  "library_load_more", "library_confirm_delete", "library_name",
  "library_save", "library_cancel", "library_source", "library_updated",
  "library_export_selected", "library_export_all", "library_export_too_large",
  "library_busy", "library_select_for_export", "library_imported",
  "library_exported",
  "library.not_found", "library.invalid_format", "library.invalid_name",
  "library.name_taken", "library.invalid_value", "library.incomplete_tone",
  "library.too_large", "library.too_many_names", "library.newer_schema",
  "library.locked", "library.unavailable", "library.io", "library.invalid_path",
  "library.file_exists", "library.preset_changed",
  "library.transfer_in_progress", "library.reason.mismatch",
  "library.reason.read_back_failed",
  "library_editor_not_preview", "library_editor_profile",
  "library_profile_source_record", "library_profile_source_fallback",
  "library_profile_source_default", "library_editor_saved",
  "library_editor_created", "library_editor_possibly_created",
  "library_editor_possibly_saved", "library_editor_unsaved_title",
  "library_editor_unsaved_body", "library_editor_discard",
  "library_editor_keep_editing", "library_editor_invalid_title",
  "library_editor_invalid_missing", "library_editor_invalid_range",
  "library_editor_invalid_enum", "library_editor_command_missing",
  "library_editor_effect_unverified", "library_editor_push_warning",
  "library_editor_conflict", "library.conflict",
  "library_editor_invalid_value", "library_editor_not_found",
  "library_editor_load_failed", "library_editor_loading",
  "library_editor_retry", "library_editor_reload",
  "library_editor_reload_body", "library_editor_save_as_new",
];

const factoryLabels = [
  "factory_title", "factory_captured_from",
  "factory_restore", "factory_restore_all",
  "factory_restore_slot_aria", "factory_restore_bank", "factory_restore_bank_aria",
  "factory_confirm_title", "factory_confirm_slot", "factory_confirm_slot_unknown",
  "factory_confirm_bank", "factory_confirm_all",
  "factory_loading", "factory_load_failed", "factory_retry",
  "factory_restoring", "factory_cancel", "factory_cancelling",
  "factory_cancelled", "factory_wrote", "factory_failed_at",
  "factory_reason.not_connected", "factory_reason.state_missing",
  "factory_reason.not_loaded", "factory_reason.device_mismatch",
  "factory_reason.inactive", "factory_reason.writes_unverified",
  "factory_reason.busy",
  "factory_restore_failed", "factory_restore_rename_failed",
  "factory_restore_timed_out", "factory_restore_in_progress",
];

const required = [
  "app_title", "nav_connect", "nav_device", "nav_tone", "nav_tools", "nav_mixer", "nav_presets", "enum.value",
  "control_reset", "control_reset_default", "control_reset_undo",
  "control_out_of_range", "control_apply",
  "tone_title", "tone_missing", "tone_preset_bank", "tone_preset_slot", "tone_preset_name", "tone_apply_notice", "tone_eq_curve", "tools_title", "tools_missing",
  ...capabilityIds.map((id) => `capability.${id}`),
  ...toneToolsLabels,
  ...settingsLabels,
  ...reasonIds.map((id) => `reason.${id}`),
  ...errorCodes.map((id) => `error.${id}`),
  ...errorReasons.map((id) => `error.reason.${id}`),
  ...gattCacheKeys,
  ...libraryLabels,
  ...factoryLabels,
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
  it("renders message parameters", () => {
    expect(labelFor("enum.value", { value: "45" })).toBe("Value 45");
  });
  it("renders the gatt cache parameters", () => {
    const text = labelFor("error.gatt_cache.characteristic", {
      device: "nexg",
      characteristic: "ab0d",
    });
    expect(text).toContain("nexg");
    expect(text).toContain("ab0d");
  });
});
