<script lang="ts">
  import type { CapabilityValue } from "../lib/api/CapabilityValue";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, type AvailabilityResult } from "../lib/availability";
  import { formatControlValue, missingEnumValue } from "../lib/control_value";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { resetTarget, resetValue, type ResetTarget } from "../lib/reset";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  type ResetAdapter = {
    target: ResetTarget | null;
    disabled: boolean;
    onReset: () => void | Promise<void>;
  };

  let {
    view,
    store = null,
    state: stateValue = null,
    onSet = null,
    busy = null,
    disabled = null,
    showReset = true,
    reset = null,
    warning = null,
  }: {
    view: CapabilityView;
    store?: PanelStore | null;
    state?: unknown;
    onSet?:
      | ((view: CapabilityView, value: CapabilityValue) => Promise<boolean> | boolean | null)
      | null;
    busy?: boolean | null;
    disabled?: AvailabilityResult | null;
    showReset?: boolean;
    reset?: ResetAdapter | null;
    warning?: string | null;
  } = $props();

  let draft = $state<number | null>(null);

  const path = $derived(view.required_state_paths[0]);
  const current = $derived(readNumber());
  const availability: AvailabilityResult = $derived(
    disabled ??
      (store
        ? capabilityAvailability(view, store.hardwareVerified, store.state, store.missing)
        : { available: true }),
  );
  const controlDisabled = $derived(
    !availability.available || (busy ?? store?.busy ?? false),
  );
  const label = $derived(labelFor(view.capability.label_key));
  const baseline = $derived(store?.baselineFor(view.capability.id));
  const target = $derived(reset ? reset.target : store ? resetTarget(view, baseline) : null);
  const resetDisabled = $derived(
    reset
      ? reset.disabled
      : target === null ||
          !availability.available ||
          !store ||
          store.busy ||
          store.refreshing ||
          current === null ||
          current === target.value,
  );

  function readNumber(): number | null {
    const raw = path ? getPath(stateValue ?? store?.state, path) : undefined;
    return typeof raw === "number" ? raw : null;
  }

  function shown(value: number | null, unit?: string): string {
    return formatControlValue(value, unit);
  }

  function preview(event: Event): void {
    draft = Number((event.currentTarget as HTMLInputElement).value);
  }

  async function write(value: CapabilityValue): Promise<boolean> {
    if (onSet) {
      return (await onSet(view, value)) ?? false;
    }
    if (!store) {
      return false;
    }
    store.rememberBaseline(view.capability.id, current);
    return store.setCapability(view.capability.id, value, false);
  }

  async function commitSlider(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const value = Number(input.value);
    const sent = availability.available
      ? await write({ type: "integer", data: value })
      : false;
    draft = null;
    if (!sent) {
      input.value = String(current ?? value);
    }
  }

  async function commitToggle(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const sent = availability.available
      ? await write({ type: "boolean", data: input.checked })
      : false;
    if (!sent) {
      input.checked = current === 1;
    }
  }

  async function commitEnum(event: Event): Promise<void> {
    const select = event.currentTarget as HTMLSelectElement;
    const sent = availability.available
      ? await write({ type: "text", data: select.value })
      : false;
    if (!sent) {
      select.value = current === null ? "" : String(current);
    }
  }

  async function resetControl(): Promise<void> {
    if (!showReset) {
      return;
    }
    if (reset) {
      if (!reset.disabled) {
        await reset.onReset();
      }
      return;
    }
    if (!store) {
      return;
    }
    const fresh = resetTarget(view, store.baselineFor(view.capability.id));
    if (!fresh || !availability.available || store.busy || store.refreshing) return;
    if (current === null || current === fresh.value) return;
    await store.setCapability(view.capability.id, resetValue(view, fresh.value), false);
  }
</script>

<div class="control" class:unavailable={!availability.available}>
  {#if view.capability.kind.kind === "toggle"}
    {@const id = `control-${view.capability.id}`}
    <div class="control-head">
      <label for={id}>{label}</label>
      <span class="control-actions">
        <span class="value">{current ?? "-"}</span>
        {#if showReset && target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={resetControl}
          >{m.control_reset()}</button>
        {/if}
      </span>
    </div>
    <input id={id} type="checkbox" checked={current === 1} disabled={controlDisabled} onchange={commitToggle} />
  {:else if view.capability.kind.kind === "slider"}
    {@const kind = view.capability.kind}
    {@const id = `control-${view.capability.id}`}
    <div class="control-head">
      <label for={id}>{label}</label>
      <span class="control-actions">
        <span class="value">{shown(draft ?? current, kind.unit ?? undefined)}</span>
        {#if showReset && target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={resetControl}
          >{m.control_reset()}</button>
        {/if}
      </span>
    </div>
    <input
      id={id}
      type="range"
      min={kind.min}
      max={kind.max}
      step={kind.step}
      value={draft ?? current ?? kind.min}
      disabled={controlDisabled}
      oninput={preview}
      onchange={commitSlider}
    />
  {:else if view.capability.kind.kind === "enum"}
    {@const kind = view.capability.kind}
    {@const id = `control-${view.capability.id}`}
    {@const extra = missingEnumValue(kind.options, current)}
    <div class="control-head">
      <label for={id}>{label}</label>
      <span class="control-actions">
        {#if showReset && target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={resetControl}
          >{m.control_reset()}</button>
        {/if}
      </span>
    </div>
    <select
      id={id}
      value={current === null ? "" : String(current)}
      disabled={controlDisabled}
      onchange={commitEnum}
    >
      {#each kind.options as option (option.value)}
        <option value={option.value}>{labelFor(option.label_key)}</option>
      {/each}
      {#if extra !== null}
        <option value={extra} disabled>
          {labelFor("enum.value", { value: extra })}
        </option>
      {/if}
    </select>
  {/if}

  {#if warning}
    <p class="warning">{warning}</p>
  {/if}

  {#if !availability.available && availability.reason}
    <p class="reason">{labelFor(`reason.${availability.reason}`)}</p>
  {/if}
</div>

<style>
  .control {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 0.65rem 0.8rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .control.unavailable {
    opacity: 0.7;
  }

  .control-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .control-actions {
    display: flex;
    align-items: center;
    gap: 0.4rem;
  }

  label {
    font-weight: 500;
  }

  .value {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
  }

  .reset {
    font: inherit;
    font-size: 0.72rem;
    padding: 0.1rem 0.35rem;
    color: var(--text-muted);
    background: var(--surface-muted);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    cursor: pointer;
  }

  .reset:disabled {
    opacity: 0.5;
    cursor: default;
  }

  input[type="range"] {
    width: 100%;
    accent-color: var(--accent);
  }

  input[type="checkbox"] {
    width: 1.1rem;
    height: 1.1rem;
    accent-color: var(--accent);
  }

  select {
    font: inherit;
    color: inherit;
    background: var(--surface-muted);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.35rem 0.5rem;
  }

  .reason {
    margin: 0;
    color: var(--danger);
    font-size: 0.82rem;
  }

  .warning {
    margin: 0;
    color: var(--warning, #b45309);
    font-size: 0.8rem;
  }
</style>
