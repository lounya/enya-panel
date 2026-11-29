<script lang="ts">
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability } from "../lib/availability";
  import { formatControlValue, missingEnumValue } from "../lib/control_value";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { resetTarget, resetValue } from "../lib/reset";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { view, store }: { view: CapabilityView; store: PanelStore } = $props();

  let draft = $state<number | null>(null);

  const path = $derived(view.required_state_paths[0]);
  const current = $derived(readNumber());
  const availability = $derived(
    capabilityAvailability(view, store.hardwareVerified, store.state, store.missing),
  );
  const disabled = $derived(!availability.available || store.busy);
  const label = $derived(labelFor(view.capability.label_key));
  const baseline = $derived(store.baselineFor(view.capability.id));
  const target = $derived(resetTarget(view, baseline));
  const resetDisabled = $derived(
    target === null ||
      !availability.available ||
      store.busy ||
      store.refreshing ||
      current === null ||
      current === target.value,
  );

  function readNumber(): number | null {
    const raw = path ? getPath(store.state, path) : undefined;
    return typeof raw === "number" ? raw : null;
  }

  function shown(value: number | null, unit?: string): string {
    return formatControlValue(value, unit);
  }

  function preview(event: Event): void {
    draft = Number((event.currentTarget as HTMLInputElement).value);
  }

  async function commitSlider(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const value = Number(input.value);
    let sent = false;
    if (availability.available) {
      store.rememberBaseline(view.capability.id, current);
      sent = await store.setCapability(view.capability.id, { type: "integer", data: value }, false);
    }
    draft = null;
    if (!sent) {
      // the write may fail, so pull the thumb back to whatever the state now says
      input.value = String(current ?? value);
    }
  }

  async function commitToggle(event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    let sent = false;
    if (availability.available) {
      store.rememberBaseline(view.capability.id, current);
      sent = await store.setCapability(
        view.capability.id,
        { type: "boolean", data: input.checked },
        false,
      );
    }
    if (!sent) {
      input.checked = current === 1;
    }
  }

  async function commitEnum(event: Event): Promise<void> {
    const select = event.currentTarget as HTMLSelectElement;
    let sent = false;
    if (availability.available) {
      store.rememberBaseline(view.capability.id, current);
      sent = await store.setCapability(
        view.capability.id,
        { type: "text", data: select.value },
        false,
      );
    }
    if (!sent) {
      select.value = current === null ? "" : String(current);
    }
  }

  async function reset(): Promise<void> {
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
        {#if target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={reset}
          >{m.control_reset()}</button>
        {/if}
      </span>
    </div>
    <input id={id} type="checkbox" checked={current === 1} disabled={disabled} onchange={commitToggle} />
  {:else if view.capability.kind.kind === "slider"}
    {@const kind = view.capability.kind}
    {@const id = `control-${view.capability.id}`}
    <div class="control-head">
      <label for={id}>{label}</label>
      <span class="control-actions">
        <span class="value">{shown(draft ?? current, kind.unit ?? undefined)}</span>
        {#if target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={reset}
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
      disabled={disabled}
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
        {#if target}
          <button
            type="button"
            class="reset"
            disabled={resetDisabled}
            title={target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}
            aria-label={`${m.control_reset()} ${label}: ${target.source === "default" ? m.control_reset_default() : m.control_reset_undo()}`}
            onclick={reset}
          >{m.control_reset()}</button>
        {/if}
      </span>
    </div>
    <select
      id={id}
      value={current === null ? "" : String(current)}
      disabled={disabled}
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
</style>
