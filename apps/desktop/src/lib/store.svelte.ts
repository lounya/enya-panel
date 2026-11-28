import type { ApiResponse } from "./api/ApiResponse";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { CapabilityView } from "./api/CapabilityView";
import type { CloneEqState } from "./api/CloneEqState";
import type { DeviceSelector } from "./api/DeviceSelector";
import type { DeviceState } from "./api/DeviceState";
import type { DeviceSummary } from "./api/DeviceSummary";
import type { StateIssue } from "./api/StateIssue";
import type { ToneNameState } from "./api/ToneNameState";
import type { ToneState } from "./api/ToneState";
import type { ToolsState } from "./api/ToolsState";
import * as daemon from "./daemon";
import { applyLocale, initialLocale, type PanelLocale } from "./i18n";

export type ConnectionState = "offline" | "online" | "connected";

export function emptyDeviceState(): DeviceState {
  return {
    version: null,
    active_state: null,
    identity: null,
    global: null,
    mixer: null,
    tone_set: null,
    reset_status: null,
    wireless: null,
    tone: null,
    tools: null,
    lamp: null,
    clone_eq: null,
  };
}

export class PanelStore {
  connection = $state<ConnectionState>("offline");
  locale = $state<PanelLocale>(initialLocale());
  device = $state<DeviceSummary | null>(null);
  hardwareVerified = $state(false);
  profileId = $state<string | null>(null);
  capabilities = $state<CapabilityView[]>([]);
  state = $state<DeviceState | null>(null);
  missing = $state<StateIssue[]>([]);
  presets = $state<ToneNameState[]>([]);
  devices = $state<DeviceSummary[]>([]);
  error = $state<string | null>(null);
  busy = $state(false);
  scanning = $state(false);

  get connected(): boolean {
    return this.connection === "connected";
  }

  toggleLocale(): void {
    const next: PanelLocale = this.locale === "en" ? "ru" : "en";
    applyLocale(next);
    this.locale = next;
  }

  clearError(): void {
    this.error = null;
  }

  async refreshStatus(): Promise<void> {
    const response = await this.call(() => daemon.daemonStatus());
    if (!response) {
      this.connection = "offline";
      return;
    }
    if (response.type === "status") {
      this.connection = response.data.connected ? "connected" : "online";
      this.device = response.data.device;
      if (response.data.connected) {
        await Promise.all([this.refreshCapabilities(), this.refreshState()]);
      } else {
        this.resetSession();
      }
      return;
    }
    if (response.type === "error") {
      this.connection = "offline";
    }
    this.fail(response);
  }

  async refreshCapabilities(): Promise<void> {
    const response = await this.call(() => daemon.capabilities());
    if (!response) {
      return;
    }
    if (response.type === "capabilities") {
      this.profileId = response.data.profile_id;
      this.hardwareVerified = response.data.hardware_verified;
      this.capabilities = response.data.capabilities;
      return;
    }
    this.fail(response);
  }

  async refreshState(): Promise<void> {
    const response = await this.call(() => daemon.state());
    if (!response) {
      return;
    }
    if (response.type === "state") {
      this.state = response.data.state;
      this.missing = response.data.missing;
      return;
    }
    this.fail(response);
  }

  async refreshTone(): Promise<void> {
    const response = await this.call(() => daemon.tone());
    if (!response) {
      return;
    }
    if (response.type === "tone") {
      this.applyTone(response.data.tone, response.data.missing);
      return;
    }
    this.fail(response);
  }

  async refreshTools(): Promise<void> {
    const response = await this.call(() => daemon.tools());
    if (!response) {
      return;
    }
    if (response.type === "tools") {
      this.applyTools(response.data.tools, response.data.missing);
      return;
    }
    this.fail(response);
  }

  async refreshCloneEq(): Promise<void> {
    const response = await this.call(() => daemon.cloneEq());
    if (!response) {
      return;
    }
    if (response.type === "clone_eq") {
      this.applyCloneEq(response.data.clone_eq, response.data.missing);
      return;
    }
    this.fail(response);
  }

  applyTone(tone: ToneState, missing: StateIssue[] = []): void {
    this.state = { ...emptyDeviceState(), ...(this.state ?? {}), tone };
    this.replaceMissing("tone.", missing);
  }

  applyTools(tools: ToolsState, missing: StateIssue[] = []): void {
    this.state = { ...emptyDeviceState(), ...(this.state ?? {}), tools };
    this.replaceMissing("tools.", missing);
  }

  applyCloneEq(cloneEq: CloneEqState, missing: StateIssue[] = []): void {
    this.state = { ...emptyDeviceState(), ...(this.state ?? {}), clone_eq: cloneEq };
    this.replaceMissing("clone_eq.", missing);
  }

  async refreshPresets(): Promise<void> {
    const response = await this.call(() => daemon.presets());
    if (!response) {
      return;
    }
    if (response.type === "presets") {
      this.presets = response.data.names;
      return;
    }
    this.fail(response);
  }

  async scan(): Promise<void> {
    this.error = null;
    this.scanning = true;
    const response = await this.call(() => daemon.scan(5000));
    this.scanning = false;
    if (!response) {
      return;
    }
    if (response.type !== "devices") {
      this.fail(response);
      return;
    }
    this.devices = response.data.devices;
    const supported = this.devices.filter((candidate) => candidate.supported);
    if (supported.length === 1 && !this.connected) {
      await this.connectTo({ type: "id", data: { id: supported[0].id } });
    }
  }

  async connectTo(selector: DeviceSelector): Promise<boolean> {
    this.error = null;
    this.busy = true;
    const response = await this.call(() => daemon.connect(selector));
    this.busy = false;
    if (!response) {
      return false;
    }
    if (response.type !== "connected") {
      this.fail(response);
      return false;
    }
    this.connection = "connected";
    this.device = response.data.device;
    await Promise.all([this.refreshCapabilities(), this.refreshState()]);
    return true;
  }

  async disconnect(): Promise<void> {
    this.error = null;
    const response = await this.call(() => daemon.disconnect());
    if (!response) {
      return;
    }
    if (response.type === "ok") {
      this.connection = "online";
      this.device = null;
      this.resetSession();
      return;
    }
    this.fail(response);
  }

  async setCapability(
    id: string,
    value: CapabilityValue,
    allowDestructive: boolean,
  ): Promise<boolean> {
    this.error = null;
    this.busy = true;
    const response = await this.call(() => daemon.setCapability(id, value, allowDestructive));
    this.busy = false;
    if (!response) {
      return false;
    }
    if (response.type !== "value") {
      this.fail(response);
      return false;
    }
    if (id.startsWith("tone.eq.clone")) {
      await this.refreshCloneEq();
    } else if (id.startsWith("tone.")) {
      await this.refreshTone();
    } else if (id.startsWith("tools.")) {
      await this.refreshTools();
    } else {
      await this.refreshState();
    }
    return true;
  }

  async selectPreset(bank: number, preset: number): Promise<boolean> {
    this.error = null;
    this.busy = true;
    const response = await this.call(() => daemon.presetSelect(bank, preset));
    this.busy = false;
    if (!response) {
      return false;
    }
    if (response.type !== "value") {
      this.fail(response);
      return false;
    }
    await this.refreshState();
    return true;
  }

  async renamePreset(bank: number, preset: number, name: string): Promise<boolean> {
    this.error = null;
    this.busy = true;
    const response = await this.call(() => daemon.presetRename(bank, preset, name, true));
    this.busy = false;
    if (!response) {
      return false;
    }
    if (response.type !== "value") {
      this.fail(response);
      return false;
    }
    if (response.data.value.type === "tone_name") {
      const renamed = response.data.value.data;
      this.presets = this.presets.map((entry) =>
        entry.bank === renamed.bank && entry.preset === renamed.preset ? renamed : entry,
      );
    }
    return true;
  }

  private replaceMissing(prefix: string, missing: StateIssue[]): void {
    this.missing = [
      ...this.missing.filter((issue) => !issue.paths.some((path) => path.startsWith(prefix))),
      ...missing,
    ];
  }

  private resetSession(): void {
    this.hardwareVerified = false;
    this.profileId = null;
    this.capabilities = [];
    this.state = null;
    this.missing = [];
    this.presets = [];
  }

  private fail(response: ApiResponse): void {
    if (response.type === "error") {
      this.error = response.data.message;
    }
  }

  private async call(request: () => Promise<ApiResponse>): Promise<ApiResponse | null> {
    try {
      return await request();
    } catch (failure) {
      this.error = String(failure);
      return null;
    }
  }
}
