import type { ApiError } from "./api/ApiError";
import type { ApiErrorCode } from "./api/ApiErrorCode";
import type { ApiErrorDetails } from "./api/ApiErrorDetails";
import type { ApiResponse } from "./api/ApiResponse";
import type { CapabilityValue } from "./api/CapabilityValue";
import type { CapabilityView } from "./api/CapabilityView";
import type { CloneEqState } from "./api/CloneEqState";
import type { DeviceSelector } from "./api/DeviceSelector";
import type { DeviceState } from "./api/DeviceState";
import type { DeviceSummary } from "./api/DeviceSummary";
import type { LibraryImportResult } from "./api/LibraryImportResult";
import type { LibraryPresetSummary } from "./api/LibraryPresetSummary";
import type { StateIssue } from "./api/StateIssue";
import type { ToneNameState } from "./api/ToneNameState";
import type { ToneSetState } from "./api/ToneSetState";
import type { ToneState } from "./api/ToneState";
import type { ToolsState } from "./api/ToolsState";
import * as daemon from "./daemon";
import { applyLocale, initialLocale, labelFor, type PanelLocale } from "./i18n";

export type ConnectionState = "offline" | "online" | "connected";

function asApiError(failure: unknown): ApiError {
  if (typeof failure === "object" && failure !== null && "code" in failure && "message" in failure) {
    const error = failure as ApiError;
    return { code: error.code, message: error.message, details: error.details ?? null };
  }
  return { code: "internal", message: String(failure), details: null };
}

function labelForOrNull(id: string, params?: Record<string, string>): string | null {
  const text = labelFor(id, params);
  return text === id ? null : text;
}

const toneBlockKeys: Record<string, string> = {
  guitar_eq: "capability.tone.eq.guitar",
  voice_eq: "capability.tone.eq.voice",
  bt_eq: "capability.tone.eq.bluetooth",
  voice_reverb: "capability.tone.eq.voice_reverb",
  comp: "capability.tone.comp",
  dist: "capability.tone.dist",
  octave: "capability.tone.octave",
  fx: "capability.tone.fx",
  dry: "capability.tone.dry",
  delay: "capability.tone.delay",
  reverb: "capability.tone.reverb",
};

function translated(key: string, fallback: string): string {
  const text = labelFor(key);
  return text === key ? fallback : text;
}

function detailText(details: ApiErrorDetails): string | null {
  if (details.type === "reason") {
    return (
      labelForOrNull(`error.reason.${details.data.reason}`) ??
      labelForOrNull(details.data.reason)
    );
  }
  if (details.type === "gatt_cache") {
    const { device, characteristic, property } = details.data;
    if (characteristic === null) {
      return labelForOrNull("error.gatt_cache.missing", { device });
    }
    if (property === null) {
      return labelForOrNull("error.gatt_cache.characteristic", { device, characteristic });
    }
    return labelForOrNull("error.gatt_cache.property", { device, characteristic, property });
  }
  if (details.type === "tone_block") {
    const block = labelFor(toneBlockKeys[details.data.block] ?? details.data.block);
    const reason = translated(
      `library.reason.${details.data.reason}`,
      details.data.reason,
    );
    return labelFor("library_push_failed", { block, reason });
  }
  if (details.type === "tone_name") {
    return labelFor("library_push_rename_failed");
  }
  return null;
}

export function errorText(response: ApiResponse): string | null {
  if (response.type !== "error") {
    return null;
  }
  const { code, message, details } = response.data;
  if (details) {
    const detail = detailText(details);
    if (detail) {
      return detail;
    }
    if (details.type === "reason" || details.type === "gatt_cache") {
      return message;
    }
  }
  const key = `error.${code}`;
  const text = labelFor(key);
  return text === key ? message : text;
}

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

const fxSlotIds = [
  "tone.effects.fx.pre_delay",
  "tone.effects.fx.level",
  "tone.effects.fx.rate",
  "tone.effects.fx.depth",
  "tone.effects.fx.range",
  "tone.effects.fx.mix",
];

export class PanelStore {
  connection = $state<ConnectionState>("offline");
  locale = $state<PanelLocale>(initialLocale());
  device = $state<DeviceSummary | null>(null);
  hardwareVerified = $state(false);
  profileId = $state<string | null>(null);
  capabilities = $state<CapabilityView[]>([]);
  state = $state<DeviceState | null>(null);
  missing = $state<StateIssue[]>([]);
  baselines = $state<Partial<Record<string, number>>>({});
  presets = $state<ToneNameState[]>([]);
  library = $state<LibraryPresetSummary[]>([]);
  libraryTotal = $state(0);
  libraryFetched = $state(0);
  libraryLoading = $state(false);
  devices = $state<DeviceSummary[]>([]);
  errorCode = $state<ApiErrorCode | null>(null);
  errorMessage = $state<string | null>(null);
  errorDetails = $state<ApiErrorDetails | null>(null);
  busy = $state(false);
  scanning = $state(false);

  private lastPresetKey: string | null = null;
  private refreshingCount = $state(0);
  private polling = false;
  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private errorEpoch = 0;
  private statusErrorEpoch: number | null = null;

  get error(): string | null {
    return this.errorMessage;
  }

  set error(value: string | null) {
    this.errorMessage = value;
  }

  get errorText(): string | null {
    if (this.errorCode === null) {
      return null;
    }
    return errorText({
      type: "error",
      data: {
        code: this.errorCode,
        message: this.errorMessage ?? "",
        details: this.errorDetails,
      },
    });
  }

  get errorReason(): string | null {
    const details = this.errorDetails;
    return details?.type === "reason" ? details.data.reason : null;
  }

  get connected(): boolean {
    return this.connection === "connected";
  }

  get refreshing(): boolean {
    return this.refreshingCount > 0;
  }

  baselineFor(id: string): number | undefined {
    return this.baselines[id];
  }

  rememberBaseline(id: string, value: number | null): void {
    if (value === null) {
      return;
    }
    if (this.baselines[id] !== undefined) {
      return;
    }
    this.baselines[id] = value;
  }

  toggleLocale(): void {
    const next: PanelLocale = this.locale === "en" ? "ru" : "en";
    applyLocale(next);
    this.locale = next;
  }

  clearError(): void {
    this.errorCode = null;
    this.errorMessage = null;
    this.errorDetails = null;
    this.statusErrorEpoch = null;
  }

  startStatusPolling(): void {
    if (this.polling) {
      return;
    }
    this.polling = true;
    this.schedulePoll(3000);
  }

  stopStatusPolling(): void {
    this.polling = false;
    this.clearPollTimer();
  }

  private schedulePoll(delay: number): void {
    this.pollTimer = setTimeout(() => {
      void this.pollOnce();
    }, delay);
  }

  private clearPollTimer(): void {
    if (this.pollTimer !== null) {
      clearTimeout(this.pollTimer);
      this.pollTimer = null;
    }
  }

  private async pollOnce(): Promise<void> {
    this.clearPollTimer();
    await this.refreshStatus();
    if (!this.polling) {
      return;
    }
    this.schedulePoll(this.connection === "offline" ? 10000 : 3000);
  }

  async refreshStatus(): Promise<void> {
    const wasConnected = this.connected;
    const response = await this.call(() => daemon.daemonStatus());
    if (!response) {
      this.statusErrorEpoch = this.errorEpoch;
      this.connection = "offline";
      this.resetSession();
      return;
    }
    if (response.type === "status") {
      if (this.statusErrorEpoch !== null && this.statusErrorEpoch === this.errorEpoch) {
        this.clearError();
      }
      this.statusErrorEpoch = null;
      this.connection = response.data.connected ? "connected" : "online";
      this.device = response.data.device;
      if (response.data.connected) {
        if (!wasConnected) {
          await Promise.all([this.refreshCapabilities(), this.refreshState()]);
        }
      } else {
        this.resetSession();
      }
      return;
    }
    if (response.type === "error") {
      this.connection = "offline";
      this.resetSession();
      this.fail(response);
      this.statusErrorEpoch = this.errorEpoch;
    }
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
    this.refreshingCount += 1;
    try {
      const response = await this.call(() => daemon.state());
      if (!response) {
        return;
      }
      if (response.type === "state") {
        this.state = response.data.state;
        this.missing = response.data.missing;
        this.syncPresetEpoch(response.data.state.tone_set, response.data.missing);
        return;
      }
      this.fail(response);
    } finally {
      this.refreshingCount -= 1;
    }
  }

  async refreshToneScreen(): Promise<void> {
    this.refreshingCount += 1;
    try {
      const response = await this.call(() => daemon.toneScreen());
      if (!response) {
        return;
      }
      if (response.type !== "tone_screen") {
        this.fail(response);
        return;
      }
      const { tone, active_state, tone_set, preset_name, missing } = response.data;
      this.state = {
        ...emptyDeviceState(),
        ...(this.state ?? {}),
        tone,
        active_state,
        tone_set,
      };
      if (preset_name !== null) {
        const at = this.presets.findIndex(
          (entry) => entry.bank === preset_name.bank && entry.preset === preset_name.preset,
        );
        this.presets =
          at === -1
            ? [...this.presets, preset_name]
            : this.presets.map((entry, index) => (index === at ? preset_name : entry));
      } else if (tone_set !== null) {
        const preset = tone_set.presets[tone_set.bank];
        this.presets = this.presets.filter(
          (entry) => !(entry.bank === tone_set.bank && entry.preset === preset),
        );
      }
      this.replaceMissing(["tone.", "active_state", "tone_set."], missing);
      this.syncPresetEpoch(tone_set, missing);
    } finally {
      this.refreshingCount -= 1;
    }
  }

  async refreshTone(): Promise<void> {
    this.refreshingCount += 1;
    try {
      const response = await this.call(() => daemon.tone());
      if (!response) {
        return;
      }
      if (response.type === "tone") {
        this.applyTone(response.data.tone, response.data.missing);
        return;
      }
      this.fail(response);
    } finally {
      this.refreshingCount -= 1;
    }
  }

  async refreshTools(): Promise<void> {
    this.refreshingCount += 1;
    try {
      const response = await this.call(() => daemon.tools());
      if (!response) {
        return;
      }
      if (response.type === "tools") {
        this.applyTools(response.data.tools, response.data.missing);
        return;
      }
      this.fail(response);
    } finally {
      this.refreshingCount -= 1;
    }
  }

  async refreshCloneEq(): Promise<void> {
    this.refreshingCount += 1;
    try {
      const response = await this.call(() => daemon.cloneEq());
      if (!response) {
        return;
      }
      if (response.type === "clone_eq") {
        this.applyCloneEq(response.data.clone_eq, response.data.missing);
        return;
      }
      this.fail(response);
    } finally {
      this.refreshingCount -= 1;
    }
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

  async refreshLibrary(): Promise<void> {
    this.clearError();
    const response = await this.call(() => daemon.libraryList(0, 200));
    if (!response) {
      return;
    }
    if (response.type === "library_list") {
      this.library = response.data.presets;
      this.libraryTotal = response.data.total;
      this.libraryFetched = response.data.presets.length;
      return;
    }
    this.fail(response);
  }

  async loadMoreLibrary(): Promise<void> {
    if (this.libraryLoading || this.libraryFetched >= this.libraryTotal) {
      return;
    }
    this.clearError();
    this.libraryLoading = true;
    const response = await this.call(() =>
      daemon.libraryList(this.libraryFetched, 200),
    );
    this.libraryLoading = false;
    if (!response) {
      return;
    }
    if (response.type !== "library_list") {
      this.fail(response);
      return;
    }
    if (response.data.presets.length === 0) {
      this.libraryTotal = this.libraryFetched;
      return;
    }
    const known = new Set(this.library.map((preset) => preset.id));
    this.library = [
      ...this.library,
      ...response.data.presets.filter((preset) => !known.has(preset.id)),
    ];
    // A repeated id means the record moved between offset pages; the skipped
    // record is only recoverable by refreshing the first page. The offset still
    // advances by the page length, not by the number of new records.
    this.libraryFetched += response.data.presets.length;
    this.libraryTotal = response.data.total;
  }

  async pullPreset(bank: number, preset: number): Promise<boolean> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.presetPull(bank, preset));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "preset_pull") {
      // The guitar may have switched even when the library insert failed.
      await Promise.all([
        this.refreshState(),
        this.refreshTone(),
        this.refreshPresets(),
      ]);
      // The transfer error is the primary failure; a read-back error must not
      // replace it.
      this.fail(response);
      return false;
    }
    this.baselines = {};
    this.lastPresetKey = null;
    await Promise.all([
      this.refreshLibrary(),
      this.refreshState(),
      this.refreshTone(),
      this.refreshPresets(),
    ]);
    return true;
  }

  async pushPreset(id: string, bank: number, preset: number): Promise<boolean> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() =>
        daemon.presetPush(id, bank, preset, true),
      );
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "preset_push") {
      // A failed push may still have written some blocks or the tone.
      await Promise.all([
        this.refreshState(),
        this.refreshTone(),
        this.refreshPresets(),
      ]);
      // The transfer error is the primary failure; a read-back error must not
      // replace it.
      this.fail(response);
      return false;
    }
    this.baselines = {};
    this.lastPresetKey = null;
    await Promise.all([
      this.refreshLibrary(),
      this.refreshState(),
      this.refreshTone(),
      this.refreshPresets(),
    ]);
    return true;
  }

  async renameLibraryPreset(id: string, name: string): Promise<boolean> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.libraryRename(id, name));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "library_rename") {
      this.fail(response);
      return false;
    }
    const renamed = response.data.preset;
    this.library = this.library.map((preset) =>
      preset.id === renamed.id ? renamed : preset,
    );
    return true;
  }

  async copyLibraryPreset(id: string): Promise<boolean> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.libraryCopy(id));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "library_copy") {
      this.fail(response);
      return false;
    }
    await this.refreshLibrary();
    return true;
  }

  async deleteLibraryPreset(id: string): Promise<boolean> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.libraryDelete(id, true));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "ok") {
      this.fail(response);
      return false;
    }
    await this.refreshLibrary();
    return true;
  }

  async importLibrary(path: string): Promise<LibraryImportResult | null> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.libraryImport(path));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return null;
    }
    if (response.type !== "library_import") {
      this.fail(response);
      return null;
    }
    await this.refreshLibrary();
    return response.data.result;
  }

  async exportLibrary(
    path: string,
    ids: string[] | null,
    overwrite: boolean,
  ): Promise<number | null> {
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() =>
        daemon.libraryExport(path, ids, overwrite),
      );
    } finally {
      this.busy = false;
    }
    if (!response) {
      return null;
    }
    if (response.type !== "library_export") {
      this.fail(response);
      return null;
    }
    return response.data.exported;
  }

  async scan(): Promise<void> {
    this.clearError();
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
    this.clearError();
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
    this.baselines = {};
    this.lastPresetKey = null;
    await Promise.all([this.refreshCapabilities(), this.refreshState()]);
    return true;
  }

  async disconnect(): Promise<void> {
    this.clearError();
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
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.setCapability(id, value, allowDestructive));
    } finally {
      this.busy = false;
    }
    if (!response) {
      return false;
    }
    if (response.type !== "value") {
      this.fail(response);
      return false;
    }
    if (id === "tone.effects.fx.type") {
      for (const slot of fxSlotIds) {
        delete this.baselines[slot];
      }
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
    this.clearError();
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
    this.baselines = {};
    this.lastPresetKey = null;
    await this.refreshState();
    return true;
  }

  async renamePreset(bank: number, preset: number, name: string): Promise<boolean> {
    this.clearError();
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

  private replaceMissing(prefixes: string | string[], missing: StateIssue[]): void {
    const list = Array.isArray(prefixes) ? prefixes : [prefixes];
    this.missing = [
      ...this.missing.filter(
        (issue) => !issue.paths.some((path) => list.some((prefix) => path.startsWith(prefix))),
      ),
      ...missing,
    ];
  }

  private syncPresetEpoch(toneSet: ToneSetState | null, missing: StateIssue[]): void {
    if (!toneSet) {
      return;
    }
    if (toneSet.presets[toneSet.bank] === undefined) {
      return;
    }
    if (missing.some((issue) => issue.paths.some((path) => path.startsWith("tone_set.")))) {
      return;
    }
    const key = `${toneSet.bank}:${toneSet.presets[toneSet.bank]}`;
    if (this.lastPresetKey !== null && this.lastPresetKey !== key) {
      this.baselines = {};
    }
    this.lastPresetKey = key;
  }

  private resetSession(): void {
    this.hardwareVerified = false;
    this.profileId = null;
    this.capabilities = [];
    this.state = null;
    this.missing = [];
    this.presets = [];
    this.baselines = {};
    this.lastPresetKey = null;
  }

  private fail(response: ApiResponse): void {
    if (response.type === "error") {
      this.errorCode = response.data.code;
      this.errorMessage = response.data.message;
      this.errorDetails = response.data.details;
      this.errorEpoch += 1;
    }
  }

  private async call(request: () => Promise<ApiResponse>): Promise<ApiResponse | null> {
    try {
      return await request();
    } catch (failure) {
      const error = asApiError(failure);
      this.errorCode = error.code;
      this.errorMessage = error.message;
      this.errorDetails = error.details;
      this.errorEpoch += 1;
      return null;
    }
  }
}
