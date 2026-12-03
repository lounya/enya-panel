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
import type { FactoryPresetDevice } from "./api/FactoryPresetDevice";
import type { FactoryPresetSummary } from "./api/FactoryPresetSummary";
import type { FactoryRestoreResult } from "./api/FactoryRestoreResult";
import type { LibraryImportResult } from "./api/LibraryImportResult";
import type { LibraryPreset } from "./api/LibraryPreset";
import type { LibraryPresetSummary } from "./api/LibraryPresetSummary";
import type { ProfileSource } from "./api/ProfileSource";
import type { StateIssue } from "./api/StateIssue";
import type { ToneNameState } from "./api/ToneNameState";
import type { ToneSetState } from "./api/ToneSetState";
import type { ToneState } from "./api/ToneState";
import type { ToolsState } from "./api/ToolsState";
import * as daemon from "./daemon";
import { applyLocale, initialLocale, labelFor, type PanelLocale } from "./i18n";
import { validPresetName } from "./preset_name";
import {
  cloneTone,
  controlValueForTone,
  invalidToneFields,
  isToneDirty,
  setTonePath,
} from "./tone_draft";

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

export type ErrorContext = "library" | "factory";

function translated(
  key: string,
  fallback: string,
  params?: Record<string, string>,
): string {
  const text = labelFor(key, params);
  if (text !== key) {
    return text;
  }
  if (!params) {
    return fallback;
  }
  return fallback.replace(/\{(\w+)\}/g, (match, name: string) => params[name] ?? match);
}

function detailText(details: ApiErrorDetails, context: ErrorContext): string | null {
  if (details.type === "reason") {
    if (context === "factory" && details.data.reason === "library.transfer_in_progress") {
      return translated(
        "factory_restore_in_progress",
        "The daemon is still writing the previous slot; wait and rerun.",
      );
    }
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
    if (context === "factory") {
      return translated(
        "factory_restore_failed",
        "Restore stopped at {block}: {reason}. The slot may be partially updated.",
        { block, reason },
      );
    }
    return labelFor("library_push_failed", { block, reason });
  }
  if (details.type === "tone_name") {
    if (context === "factory") {
      return translated(
        "factory_restore_rename_failed",
        "The tone was written, but the slot name was not changed.",
      );
    }
    return labelFor("library_push_rename_failed");
  }
  return null;
}

export function errorText(
  response: ApiResponse,
  context: ErrorContext = "library",
): string | null {
  if (response.type !== "error") {
    return null;
  }
  const { code, message, details } = response.data;
  if (context === "factory" && code === "timeout") {
    return translated(
      "factory_restore_timed_out",
      "The guitar did not answer in time. The daemon may still be writing this slot; wait and rerun.",
    );
  }
  if (details) {
    const detail = detailText(details, context);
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

export type LibraryEditor = {
  preset: LibraryPreset | null;
  isNew: boolean;
  name: string;
  capabilities: CapabilityView[];
  profileId: string;
  profileSource: ProfileSource;
  hardwareVerified: boolean;
  draft: ToneState;
  initial: ToneState;
  dirty: boolean;
  busy: boolean;
  error: string | null;
  errorReason: string | null;
};

export type FactoryRestoreScope = "slot" | "bank" | "all";

export type FactoryBlockReason =
  | "not_connected"
  | "state_missing"
  | "profile_unverified"
  | "not_loaded"
  | "device_mismatch"
  | "inactive"
  | "writes_unverified"
  | "busy";

export type FactoryProgress = {
  scope: FactoryRestoreScope;
  current: number;
  total: number;
  slot: string;
  name: string;
};

export type FactoryOutcome = {
  kind: "wrote" | "cancelled";
  written: number;
  total: number;
};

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
  libraryEditor = $state<LibraryEditor | null>(null);
  libraryEditorError = $state<{ presetId: string; message: string } | null>(null);
  libraryEditorLoading = $state(false);
  libraryNotice = $state<string | null>(null);
  libraryAvailable = $state(false);
  libraryErrorText = $state<string | null>(null);
  libraryEditorOpener: HTMLElement | null = null;
  devices = $state<DeviceSummary[]>([]);
  errorCode = $state<ApiErrorCode | null>(null);
  errorMessage = $state<string | null>(null);
  errorDetails = $state<ApiErrorDetails | null>(null);
  busy = $state(false);
  scanning = $state(false);
  factoryDevice = $state<FactoryPresetDevice | null>(null);
  factoryPresets = $state<FactoryPresetSummary[]>([]);
  factoryWritesVerified = $state(false);
  factoryLoaded = $state(false);
  factoryLoadError = $state<string | null>(null);
  factoryRestoring = $state<FactoryProgress | null>(null);
  factoryRestoreCancelling = $state(false);
  factoryRestoreCancelled = $state(false);
  factoryFailedSlot = $state<string | null>(null);
  factoryOutcome = $state<FactoryOutcome | null>(null);
  factoryErrorActive = $state(false);

  private lastPresetKey: string | null = null;
  private refreshingCount = $state(0);
  private polling = false;
  private pollTimer: ReturnType<typeof setTimeout> | null = null;
  private errorEpoch = 0;
  private statusErrorEpoch: number | null = null;
  private libraryEditorEpoch = 0;
  private libraryRefresh: Promise<void> | null = null;
  private libraryLoadMore: Promise<void> | null = null;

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

  get factoryDeviceMatches(): boolean {
    const catalog = this.factoryDevice;
    const version = this.state?.version;
    if (!catalog || !version) {
      return false;
    }
    if (!catalog.model || !catalog.firmware || !version.device_name || !version.device_version) {
      return false;
    }
    return (
      catalog.model === version.device_name &&
      catalog.firmware === version.device_version
    );
  }

  get factoryBlockReason(): FactoryBlockReason | null {
    if (!this.connected) {
      return "not_connected";
    }
    if (!this.state || !this.state.version || this.state.active_state == null) {
      return "state_missing";
    }
    if (!this.factoryLoaded) {
      return "not_loaded";
    }
    if (!this.hardwareVerified) {
      return "profile_unverified";
    }
    if (!this.factoryDeviceMatches) {
      return "device_mismatch";
    }
    if (this.state.active_state !== 1) {
      return "inactive";
    }
    if (!this.factoryWritesVerified) {
      return "writes_unverified";
    }
    if (this.busy || this.factoryRestoring) {
      return "busy";
    }
    return null;
  }

  get factoryErrorText(): string | null {
    if (this.errorCode === null) {
      return null;
    }
    return errorText(
      {
        type: "error",
        data: {
          code: this.errorCode,
          message: this.errorMessage ?? "",
          details: this.errorDetails,
        },
      },
      "factory",
    );
  }

  get factoryRestoreErrorVisible(): boolean {
    return (
      this.factoryErrorActive &&
      (this.factoryFailedSlot !== null || this.factoryErrorText !== null)
    );
  }

  get refreshing(): boolean {
    return this.refreshingCount > 0;
  }

  get libraryEditorCanSave(): boolean {
    const editor = this.libraryEditor;
    const terminal =
      editor?.errorReason === "library.conflict" ||
      editor?.errorReason === "library.not_found" ||
      editor?.errorReason === "library.possibly_saved" ||
      editor?.errorReason === "library.possibly_created" ||
      editor?.errorReason === "library.invalid_value";
    if (!editor || editor.busy || this.busy || terminal) {
      return false;
    }
    if (!editor.isNew && !editor.dirty) {
      return false;
    }
    return invalidToneFields(editor.capabilities, editor.draft).length === 0;
  }

  get libraryEditorInvalid(): ReturnType<typeof invalidToneFields> {
    const editor = this.libraryEditor;
    return editor ? invalidToneFields(editor.capabilities, editor.draft) : [];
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
    this.libraryNotice = null;
    this.factoryErrorActive = false;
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

  async refreshFactoryPresets(): Promise<void> {
    this.factoryErrorActive = false;
    const response = await this.call(() => daemon.factoryPresets());
    if (!response) {
      this.factoryLoadError = this.factoryErrorText ?? this.errorText;
      return;
    }
    if (response.type === "factory_presets") {
      this.factoryDevice = response.data.device;
      this.factoryPresets = response.data.presets;
      this.factoryWritesVerified = response.data.writes_verified;
      this.factoryLoaded = true;
      this.factoryLoadError = null;
      this.factoryFailedSlot = null;
      this.factoryOutcome = null;
      this.factoryErrorActive = false;
      return;
    }
    this.failFactoryLoad(response);
    this.factoryLoadError = this.factoryErrorText ?? this.errorText;
  }

  async refreshLibrary(fresh = false): Promise<void> {
    for (;;) {
      const inFlight = this.libraryRefresh;
      if (inFlight) {
        if (!fresh) return inFlight;
        await inFlight;
        continue;
      }
      const run = (async () => {
        if (this.libraryLoadMore) await this.libraryLoadMore;
        await this.fetchFirstLibraryPage();
      })();
      this.libraryRefresh = run;
      try {
        await run;
      } finally {
        if (this.libraryRefresh === run) this.libraryRefresh = null;
      }
      return;
    }
  }

  async loadMoreLibrary(): Promise<void> {
    if (this.libraryLoadMore) return this.libraryLoadMore;
    const run = (async () => {
      if (this.libraryRefresh) await this.libraryRefresh;
      await this.fetchNextLibraryPage();
    })();
    this.libraryLoadMore = run;
    try {
      await run;
    } finally {
      if (this.libraryLoadMore === run) this.libraryLoadMore = null;
    }
  }

  private async fetchFirstLibraryPage(): Promise<void> {
    this.clearError();
    this.libraryLoading = true;
    try {
      const response = await this.call(() => daemon.libraryList(0, 200));
      if (!response) {
        this.markLibraryTransportFailure();
        return;
      }
      if (response.type === "library_list") {
        this.library = response.data.presets;
        this.libraryTotal = response.data.total;
        this.libraryFetched = response.data.presets.length;
        this.libraryAvailable = true;
        this.libraryErrorText = null;
        return;
      }
      this.fail(response);
      this.libraryAvailable = false;
      this.libraryErrorText = this.errorText;
    } finally {
      this.libraryLoading = false;
    }
  }

  private async fetchNextLibraryPage(): Promise<void> {
    if (!this.libraryAvailable) {
      return;
    }
    if (this.libraryFetched >= this.libraryTotal) {
      return;
    }
    this.clearError();
    this.libraryLoading = true;
    try {
      const response = await this.call(() =>
        daemon.libraryList(this.libraryFetched, 200),
      );
      if (!response) {
        this.markLibraryTransportFailure();
        return;
      }
      if (response.type !== "library_list") {
        this.fail(response);
        this.libraryAvailable = false;
        this.libraryErrorText = this.errorText;
        return;
      }
      if (response.data.presets.length === 0) {
        this.libraryTotal = this.libraryFetched;
        this.libraryAvailable = true;
        this.libraryErrorText = null;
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
      this.libraryAvailable = true;
      this.libraryErrorText = null;
    } finally {
      this.libraryLoading = false;
    }
  }

  async pullPreset(bank: number, preset: number): Promise<boolean> {
    if (!this.libraryAvailable) {
      return false;
    }
    this.clearError();
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.presetPull(bank, preset));
    } finally {
      this.busy = false;
    }
    if (!response) {
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return false;
    }
    if (response.type !== "preset_pull") {
      // The guitar may have switched even when the library insert failed.
      await Promise.all([
        this.refreshLibrary(true),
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
      this.refreshLibrary(true),
      this.refreshState(),
      this.refreshTone(),
      this.refreshPresets(),
    ]);
    return true;
  }

  async pushPreset(id: string, bank: number, preset: number): Promise<boolean> {
    if (!this.libraryAvailable) {
      return false;
    }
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
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return false;
    }
    if (response.type !== "preset_push") {
      // A failed push may still have written some blocks or the tone.
      await Promise.all([
        this.refreshLibrary(true),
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
      this.refreshLibrary(true),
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
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return false;
    }
    if (response.type !== "library_rename") {
      await this.refreshLibrary(true);
      this.fail(response);
      return false;
    }
    const renamed = response.data.preset;
    this.library = this.library.map((preset) =>
      preset.id === renamed.id ? renamed : preset,
    );
    // A refresh started before the rename could still overwrite the new name.
    await this.refreshLibrary(true);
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
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return false;
    }
    if (response.type !== "library_copy") {
      await this.refreshLibrary(true);
      this.fail(response);
      return false;
    }
    await this.refreshLibrary(true);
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
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return false;
    }
    if (response.type !== "ok") {
      await this.refreshLibrary(true);
      this.fail(response);
      return false;
    }
    await this.refreshLibrary(true);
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
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      return null;
    }
    if (response.type !== "library_import") {
      await this.refreshLibrary(true);
      this.fail(response);
      return null;
    }
    await this.refreshLibrary(true);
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
      this.markLibraryTransportFailure();
      return null;
    }
    if (response.type !== "library_export") {
      this.fail(response);
      return null;
    }
    return response.data.exported;
  }

  async openLibraryEditor(id: string): Promise<boolean> {
    if (this.libraryEditorLoading || this.busy) {
      return false;
    }
    if (
      typeof document !== "undefined" &&
      !this.libraryEditor &&
      !this.libraryEditorError
    ) {
      this.libraryEditorOpener =
        document.activeElement instanceof HTMLElement ? document.activeElement : null;
    }
    const epoch = ++this.libraryEditorEpoch;
    this.clearError();
    this.libraryNotice = null;
    this.libraryEditor = null;
    this.libraryEditorError = null;
    this.libraryEditorLoading = true;
    this.busy = true;
    let presetResponse: ApiResponse | null = null;
    let capsResponse: ApiResponse | null = null;
    let presetFailure: ApiError | null = null;
    let capsFailure: ApiError | null = null;
    try {
      const [presetLoad, capsLoad] = await Promise.all([
        this.callQuiet(() => daemon.libraryGet(id)),
        this.callQuiet(() => daemon.libraryCapabilities(id)),
      ]);
      presetResponse = presetLoad.response;
      presetFailure = presetLoad.error;
      capsResponse = capsLoad.response;
      capsFailure = capsLoad.error;
    } finally {
      if (epoch === this.libraryEditorEpoch) {
        this.busy = false;
        this.libraryEditorLoading = false;
      }
    }
    if (epoch !== this.libraryEditorEpoch) {
      return false;
    }
    if (!presetResponse || !capsResponse) {
      const failure = presetFailure ?? capsFailure;
      if (failure) {
        this.errorCode = failure.code;
        this.errorMessage = failure.message;
        this.errorDetails = failure.details;
        this.errorEpoch += 1;
      }
      this.markLibraryTransportFailure();
      this.libraryEditorError = {
        presetId: id,
        message: this.errorText ?? labelFor("library_editor_load_failed"),
      };
      return false;
    }
    if (presetResponse.type !== "library_preset") {
      this.fail(presetResponse);
      this.libraryEditorError = {
        presetId: id,
        message: this.errorText ?? labelFor("library_editor_load_failed"),
      };
      return false;
    }
    if (capsResponse.type !== "library_capabilities") {
      this.fail(capsResponse);
      this.libraryEditorError = {
        presetId: id,
        message: this.errorText ?? labelFor("library_editor_load_failed"),
      };
      return false;
    }
    const preset = presetResponse.data.preset;
    const caps = capsResponse.data;
    const draft = cloneTone(preset.tone);
    this.libraryEditor = {
      preset,
      isNew: false,
      name: preset.name,
      capabilities: caps.capabilities,
      profileId: caps.profile_id,
      profileSource: caps.profile_source,
      hardwareVerified: caps.hardware_verified,
      draft,
      initial: cloneTone(draft),
      dirty: false,
      busy: false,
      error: null,
      errorReason: null,
    };
    this.libraryEditorError = null;
    this.libraryAvailable = true;
    this.libraryErrorText = null;
    return true;
  }

  async startNewLibraryPreset(name: string): Promise<boolean> {
    if (!validPresetName(name) || this.busy || this.libraryEditorLoading) {
      return false;
    }
    if (
      typeof document !== "undefined" &&
      !this.libraryEditor &&
      !this.libraryEditorError
    ) {
      this.libraryEditorOpener =
        document.activeElement instanceof HTMLElement ? document.activeElement : null;
    }
    this.clearError();
    this.libraryNotice = null;
    this.libraryEditorError = null;
    const epoch = ++this.libraryEditorEpoch;
    this.busy = true;
    let response: ApiResponse | null = null;
    try {
      response = await this.call(() => daemon.libraryCapabilities(null));
    } finally {
      this.busy = false;
    }
    if (epoch !== this.libraryEditorEpoch) {
      return false;
    }
    if (!response) {
      this.markLibraryTransportFailure();
      return false;
    }
    if (response.type !== "library_capabilities") {
      this.fail(response);
      return false;
    }
    const caps = response.data;
    const draft = cloneTone(caps.neutral_tone);
    this.libraryEditor = {
      preset: null,
      isNew: true,
      name,
      capabilities: caps.capabilities,
      profileId: caps.profile_id,
      profileSource: caps.profile_source,
      hardwareVerified: caps.hardware_verified,
      draft,
      initial: cloneTone(draft),
      dirty: false,
      busy: false,
      error: null,
      errorReason: null,
    };
    return true;
  }

  setLibraryDraftValue(view: CapabilityView, value: CapabilityValue): boolean {
    const editor = this.libraryEditor;
    if (!editor) {
      return false;
    }
    const path = view.required_state_paths[0];
    if (!path) {
      return false;
    }
    const toneValue = controlValueForTone(view.capability.kind, value);
    if (toneValue === null) {
      return false;
    }
    const wrapper = { tone: editor.draft };
    if (!setTonePath(wrapper, path, toneValue)) {
      return false;
    }
    const terminal =
      editor.errorReason === "library.conflict" ||
      editor.errorReason === "library.not_found" ||
      editor.errorReason === "library.possibly_created";
    if (!terminal) {
      this.clearError();
    }
    this.libraryEditor = {
      ...editor,
      draft: wrapper.tone,
      dirty: isToneDirty(editor.initial, wrapper.tone),
      error: terminal ? editor.error : null,
      errorReason: terminal ? editor.errorReason : null,
    };
    return true;
  }

  async saveLibraryDraft(): Promise<boolean> {
    const editor = this.libraryEditor;
    if (!editor || editor.isNew || !editor.preset || !this.libraryEditorCanSave) {
      return false;
    }
    const preset = editor.preset;
    const epoch = this.libraryEditorEpoch;
    this.clearError();
    this.libraryEditor = {
      ...editor,
      busy: true,
      error: null,
      errorReason: null,
    };
    const response = await this.call(() =>
      daemon.libraryUpdate(preset.id, editor.draft, preset.updated_at),
    );
    if (epoch !== this.libraryEditorEpoch) return false;
    if (!response) {
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      if (epoch !== this.libraryEditorEpoch) return false;
      const current = this.libraryEditor;
      if (current) {
        this.libraryEditor = {
          ...current,
          busy: false,
          error: labelFor("library_editor_possibly_saved"),
          errorReason: "library.possibly_saved",
        };
      }
      return false;
    }
    if (response.type !== "library_preset") {
      this.fail(response);
      const reason = this.errorReason;
      const message =
        reason === "library.conflict"
          ? labelFor("library_editor_conflict")
          : reason === "library.not_found"
            ? labelFor("library_editor_not_found")
            : reason === "library.invalid_value"
              ? labelFor("library_editor_invalid_value", {
                  message: this.errorMessage ?? "",
                })
              : this.errorText;
      await this.refreshLibrary(true);
      if (epoch !== this.libraryEditorEpoch) return false;
      this.fail(response);
      const current = this.libraryEditor;
      if (current) {
        this.libraryEditor = {
          ...current,
          busy: false,
          error: message,
          errorReason: reason,
        };
      }
      return false;
    }
    await this.refreshLibrary(true);
    if (epoch !== this.libraryEditorEpoch) return false;
    this.libraryEditor = null;
    this.libraryNotice = labelFor("library_editor_saved");
    return true;
  }

  async createLibraryPreset(): Promise<boolean> {
    const editor = this.libraryEditor;
    if (!editor || !editor.isNew || !this.libraryEditorCanSave) {
      return false;
    }
    return this.createFromDraft(editor.name);
  }

  async saveDraftAsNew(name: string): Promise<boolean> {
    if (!this.libraryEditor || !validPresetName(name)) {
      return false;
    }
    return this.createFromDraft(name);
  }

  private async createFromDraft(name: string): Promise<boolean> {
    const editor = this.libraryEditor;
    if (!editor || editor.busy || this.busy) {
      return false;
    }
    if (invalidToneFields(editor.capabilities, editor.draft).length > 0) {
      return false;
    }
    const epoch = this.libraryEditorEpoch;
    this.clearError();
    this.libraryEditor = {
      ...editor,
      busy: true,
      error: null,
      errorReason: null,
    };
    const response = await this.call(() => daemon.libraryCreate(name, editor.draft));
    if (epoch !== this.libraryEditorEpoch) return false;
    if (!response) {
      this.markLibraryTransportFailure();
      await this.refreshLibrary(true);
      if (epoch !== this.libraryEditorEpoch) return false;
      const current = this.libraryEditor;
      if (current) {
        this.libraryEditor = {
          ...current,
          busy: false,
          error: labelFor("library_editor_possibly_created"),
          errorReason: "library.possibly_created",
        };
      }
      return false;
    }
    if (response.type !== "library_preset") {
      this.fail(response);
      const reason = this.errorReason;
      const message =
        reason === "library.invalid_value"
          ? labelFor("library_editor_invalid_value", {
              message: this.errorMessage ?? "",
            })
          : this.errorText;
      await this.refreshLibrary(true);
      if (epoch !== this.libraryEditorEpoch) return false;
      this.fail(response);
      const current = this.libraryEditor;
      if (current) {
        this.libraryEditor = {
          ...current,
          busy: false,
          error: message,
          errorReason: reason,
        };
      }
      return false;
    }
    await this.refreshLibrary(true);
    if (epoch !== this.libraryEditorEpoch) return false;
    this.libraryEditor = null;
    this.libraryNotice = labelFor("library_editor_created");
    return true;
  }

  async reloadLibraryEditor(): Promise<boolean> {
    const editor = this.libraryEditor;
    if (!editor || editor.isNew || !editor.preset) {
      return false;
    }
    return this.openLibraryEditor(editor.preset.id);
  }

  async retryLibraryEditor(): Promise<boolean> {
    const failed = this.libraryEditorError;
    if (!failed) {
      return false;
    }
    return this.openLibraryEditor(failed.presetId);
  }

  discardLibraryDraft(): void {
    this.libraryEditorEpoch += 1;
    this.libraryEditor = null;
    this.libraryEditorError = null;
    this.libraryEditorLoading = false;
    this.busy = false;
    this.clearError();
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

  restoreFactorySlot(bank: number, preset: number): Promise<void> {
    return this.runFactoryBatch("slot", [{ bank, preset }]);
  }

  restoreFactoryBank(bank: number): Promise<void> {
    return this.runFactoryBatch(
      "bank",
      Array.from({ length: 5 }, (_, preset) => ({ bank, preset })),
    );
  }

  restoreAllFactory(): Promise<void> {
    const slots: Array<{ bank: number; preset: number }> = [];
    for (let bank = 0; bank < 4; bank += 1) {
      for (let preset = 0; preset < 5; preset += 1) {
        slots.push({ bank, preset });
      }
    }
    return this.runFactoryBatch("all", slots);
  }

  cancelFactoryRestore(): void {
    const scope = this.factoryRestoring?.scope;
    if (scope !== "bank" && scope !== "all") {
      return;
    }
    this.factoryRestoreCancelling = true;
  }

  private async runFactoryBatch(
    scope: FactoryRestoreScope,
    slots: Array<{ bank: number; preset: number }>,
  ): Promise<void> {
    this.clearError();
    this.factoryRestoreCancelled = false;
    this.factoryRestoreCancelling = false;
    this.factoryOutcome = null;
    this.factoryFailedSlot = null;
    this.factoryErrorActive = false;
    this.busy = true;
    let written = 0;
    let failed = false;
    try {
      for (let index = 0; index < slots.length; index += 1) {
        if (this.factoryRestoreCancelling) {
          this.factoryRestoreCancelled = true;
          break;
        }
        const { bank, preset } = slots[index];
        const slot = `${bank + 1}:${preset + 1}`;
        this.factoryRestoring = {
          scope,
          current: index + 1,
          total: slots.length,
          slot,
          name: this.factorySlotName(bank, preset),
        };
        const response = await this.call(() =>
          daemon.factoryRestore(bank, preset, true),
        );
        if (!response) {
          const captured = {
            errorCode: this.errorCode,
            errorMessage: this.errorMessage,
            errorDetails: this.errorDetails,
            errorEpoch: this.errorEpoch,
            libraryErrorText: this.libraryErrorText,
          };
          await this.refreshFactoryAfterBatch();
          this.errorCode = captured.errorCode;
          this.errorMessage = captured.errorMessage;
          this.errorDetails = captured.errorDetails;
          this.errorEpoch = captured.errorEpoch;
          this.libraryErrorText = captured.libraryErrorText;
          this.factoryFailedSlot = slot;
          this.factoryErrorActive = true;
          failed = true;
          break;
        }
        if (response.type !== "factory_restore") {
          // The slot error is the primary failure; a read-back error must not
          // replace it, and a factory path never touches the library panel.
          await this.refreshFactoryAfterBatch();
          this.failFactory(response);
          this.factoryFailedSlot = slot;
          failed = true;
          break;
        }
        this.applyFactoryResult(response.data.result);
        written += 1;
      }
      if (!failed) {
        this.factoryOutcome = {
          kind: written === slots.length ? "wrote" : "cancelled",
          written,
          total: slots.length,
        };
        await this.refreshFactoryAfterBatch();
      }
    } finally {
      this.factoryRestoring = null;
      this.factoryRestoreCancelling = false;
      this.busy = false;
    }
  }

  private factorySlotName(bank: number, preset: number): string {
    const entry = this.presets.find(
      (candidate) => candidate.bank === bank && candidate.preset === preset,
    );
    return entry?.name || `#${preset + 1}`;
  }

  private applyFactoryResult(result: FactoryRestoreResult): void {
    this.factoryPresets = this.factoryPresets.map((entry) =>
      entry.bank === result.bank && entry.preset === result.preset
        ? { ...entry, name: result.name }
        : entry,
    );
    this.presets = this.presets.map((entry) =>
      entry.bank === result.bank && entry.preset === result.preset
        ? { ...entry, name: result.name }
        : entry,
    );
    if (this.state) {
      this.state = {
        ...this.state,
        tone_set: result.tone_set,
        tone: result.tone,
      };
    }
    this.baselines = {};
    this.lastPresetKey = null;
  }

  private async refreshFactoryAfterBatch(): Promise<void> {
    await Promise.all([
      this.refreshState(),
      this.refreshTone(),
      this.refreshPresets(),
    ]);
  }

  private failFactory(response: ApiResponse): void {
    this.assignFactoryError(response);
    this.factoryErrorActive = true;
  }

  private failFactoryLoad(response: ApiResponse): void {
    this.assignFactoryError(response);
  }

  private assignFactoryError(response: ApiResponse): void {
    if (response.type === "error") {
      this.errorCode = response.data.code;
      this.errorMessage = response.data.message;
      this.errorDetails = response.data.details;
      this.errorEpoch += 1;
    }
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
      this.factoryErrorActive = false;
      this.factoryFailedSlot = null;
      this.errorCode = response.data.code;
      this.errorMessage = response.data.message;
      this.errorDetails = response.data.details;
      this.errorEpoch += 1;
      if (response.data.code === "library" && this.errorReason !== "library.io") {
        const reason = this.errorReason;
        if (reason === "library.locked" || reason === "library.newer_schema") {
          this.libraryAvailable = false;
        }
        this.libraryErrorText = this.errorText;
      }
    }
  }

  private markLibraryTransportFailure(): void {
    this.libraryAvailable = false;
    this.libraryErrorText = this.errorText;
  }

  private async call(request: () => Promise<ApiResponse>): Promise<ApiResponse | null> {
    try {
      return await request();
    } catch (failure) {
      const error = asApiError(failure);
      this.factoryErrorActive = false;
      this.factoryFailedSlot = null;
      this.errorCode = error.code;
      this.errorMessage = error.message;
      this.errorDetails = error.details;
      this.errorEpoch += 1;
      return null;
    }
  }

  // Unlike `call`, this never touches store error state; the caller decides
  // whether a failure is still current after an epoch check.
  private async callQuiet(
    request: () => Promise<ApiResponse>,
  ): Promise<{ response: ApiResponse | null; error: ApiError | null }> {
    try {
      return { response: await request(), error: null };
    } catch (failure) {
      return { response: null, error: asApiError(failure) };
    }
  }
}
