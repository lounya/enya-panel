import { invoke } from "@tauri-apps/api/core";
import type { ApiResponse } from "./api/ApiResponse";
import type { CapabilityId } from "./api/CapabilityId";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { DeviceSelector } from "./api/DeviceSelector";
import type { ToneState } from "./api/ToneState";

export function daemonStatus(): Promise<ApiResponse> {
  return invoke<ApiResponse>("daemon_status");
}

export function scan(timeoutMs: number): Promise<ApiResponse> {
  return invoke<ApiResponse>("scan", { timeoutMs });
}

export function connect(selector: DeviceSelector): Promise<ApiResponse> {
  return invoke<ApiResponse>("connect", { selector });
}

export function disconnect(): Promise<ApiResponse> {
  return invoke<ApiResponse>("disconnect");
}

export function capabilities(): Promise<ApiResponse> {
  return invoke<ApiResponse>("capabilities");
}

export function state(): Promise<ApiResponse> {
  return invoke<ApiResponse>("state");
}

export function tone(): Promise<ApiResponse> {
  return invoke<ApiResponse>("tone");
}

export function toneScreen(): Promise<ApiResponse> {
  return invoke<ApiResponse>("tone_screen");
}

export function tools(): Promise<ApiResponse> {
  return invoke<ApiResponse>("tools");
}

export function cloneEq(): Promise<ApiResponse> {
  return invoke<ApiResponse>("clone_eq");
}

export function presets(): Promise<ApiResponse> {
  return invoke<ApiResponse>("presets");
}

export function setCapability(
  id: CapabilityId,
  value: CapabilityValue,
  allowDestructive: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("set_capability", { id, value, allowDestructive });
}

export function presetSelect(bank: number, preset: number): Promise<ApiResponse> {
  return invoke<ApiResponse>("preset_select", { bank, preset });
}

export function presetRename(
  bank: number,
  preset: number,
  name: string,
  allowDestructive: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("preset_rename", {
    bank,
    preset,
    name,
    allowDestructive,
  });
}

export function libraryList(offset: number, limit: number): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_list", { offset, limit });
}

export function libraryGet(id: string): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_get", { id });
}

export function libraryRename(id: string, name: string): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_rename", { id, name });
}

export function libraryCopy(id: string): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_copy", { id });
}

export function libraryDelete(
  id: string,
  allowDestructive: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_delete", { id, allowDestructive });
}

export function libraryImport(path: string): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_import", { path });
}

export function libraryExport(
  path: string,
  ids: string[] | null,
  overwrite: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_export", { path, ids, overwrite });
}

export function libraryCapabilities(
  presetId: string | null,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_capabilities", { presetId });
}

export function libraryUpdate(
  id: string,
  tone: ToneState,
  expectedUpdatedAt: string | null,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_update", {
    id,
    tone,
    expectedUpdatedAt,
  });
}

export function libraryCreate(
  name: string,
  tone: ToneState | null,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("library_create", { name, tone });
}

export function presetPull(bank: number, preset: number): Promise<ApiResponse> {
  return invoke<ApiResponse>("preset_pull", { bank, preset });
}

export function presetPush(
  id: string,
  bank: number,
  preset: number,
  allowDestructive: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("preset_push", {
    id,
    bank,
    preset,
    allowDestructive,
  });
}

export function factoryPresets(): Promise<ApiResponse> {
  return invoke<ApiResponse>("factory_presets");
}

export function factoryRestore(
  bank: number,
  preset: number,
  allowDestructive: boolean,
): Promise<ApiResponse> {
  return invoke<ApiResponse>("factory_restore", {
    bank,
    preset,
    allowDestructive,
  });
}
