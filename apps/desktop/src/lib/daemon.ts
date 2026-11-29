import { invoke } from "@tauri-apps/api/core";
import type { ApiResponse } from "./api/ApiResponse";
import type { CapabilityId } from "./api/CapabilityId";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { DeviceSelector } from "./api/DeviceSelector";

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
