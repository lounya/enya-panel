<script lang="ts">
  import { onMount } from "svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { formatControlValue } from "../lib/control_value";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  let drafts = $state<Record<string, number>>({});

  const controls = $derived(groupChildren(store.capabilities, "mixer"));

  onMount(() => {
    void store.refreshState();
  });

  function current(view: CapabilityView): number | null {
    const path = view.required_state_paths[0];
    const raw = path ? getPath(store.state, path) : undefined;
    return typeof raw === "number" ? raw : null;
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }

  function draft(view: CapabilityView): number {
    return drafts[view.capability.id] ?? current(view) ?? 0;
  }

  function preview(view: CapabilityView, event: Event): void {
    const value = Number((event.currentTarget as HTMLInputElement).value);
    drafts = { ...drafts, [view.capability.id]: value };
  }

  function clearDraft(view: CapabilityView): void {
    const next = { ...drafts };
    delete next[view.capability.id];
    drafts = next;
  }

  async function commit(view: CapabilityView, event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const value = Number(input.value);
    let sent = false;
    if (availability(view).available) {
      sent = await store.setCapability(view.capability.id, { type: "integer", data: value }, false);
    }
    clearDraft(view);
    if (!sent) {
      // the write may fail, so pull the thumb back to whatever the state now says
      input.value = String(current(view) ?? value);
    }
  }

  async function toggle(view: CapabilityView, event: Event): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    let sent = false;
    if (availability(view).available) {
      const on = current(view) === 1;
      sent = await store.setCapability(view.capability.id, { type: "boolean", data: !on }, false);
    }
    if (!sent) {
      input.checked = current(view) === 1;
    }
  }
</script>

<section class="panel">
  <h2>{m.mixer_title()}</h2>

  {#if controls.length === 0}
    <p class="muted">{m.device_missing_paths()}</p>
  {:else}
    {#each controls as view (view.capability.id)}
      {@const availability = capabilityAvailability(view, store.hardwareVerified, store.state, store.missing)}
      {@const label = labelFor(view.capability.label_key)}
      <div class="control" class:unavailable={!availability.available}>
        {#if view.capability.kind.kind === "toggle"}
          <div class="control-head">
            <label for={`control-${view.capability.id}`}>{label}</label>
            <span class="value">{current(view) ?? "-"}</span>
          </div>
          <input
            id={`control-${view.capability.id}`}
            type="checkbox"
            checked={current(view) === 1}
            disabled={!availability.available || store.busy}
            onchange={(event) => toggle(view, event)}
          />
        {:else if view.capability.kind.kind === "slider"}
          <div class="control-head">
            <label for={`control-${view.capability.id}`}>{label}</label>
            <span class="value">
              {formatControlValue(current(view), view.capability.kind.unit ?? undefined)}
            </span>
          </div>
          <input
            id={`control-${view.capability.id}`}
            type="range"
            min={view.capability.kind.min}
            max={view.capability.kind.max}
            step={view.capability.kind.step}
            value={draft(view)}
            disabled={!availability.available || store.busy}
            oninput={(event) => preview(view, event)}
            onchange={(event) => commit(view, event)}
          />
        {:else}
          <div class="control-head">
            <span>{label}</span>
            <span class="value">{current(view) ?? "-"}</span>
          </div>
        {/if}

        {#if !availability.available && availability.reason}
          <p class="reason">{labelFor(`reason.${availability.reason}`)}</p>
        {/if}
      </div>
    {/each}
  {/if}
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
    max-width: 720px;
  }

  h2 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
  }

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

  label {
    font-weight: 500;
  }

  .value {
    color: var(--text-muted);
    font-variant-numeric: tabular-nums;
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

  .reason {
    margin: 0;
    color: var(--danger);
    font-size: 0.82rem;
  }
</style>
