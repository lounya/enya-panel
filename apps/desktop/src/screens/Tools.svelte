<script lang="ts">
  import { onMount } from "svelte";
  import Control from "../components/Control.svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { formatBpm, parseBpm } from "../lib/bpm";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const sections = $derived(groupChildren(store.capabilities, "tools"));
  const bpm = $derived(readNumber("tools.bpm"));

  let bpmDraft = $state<string | null>(null);

  onMount(() => {
    void store.refreshTools();
  });

  function readNumber(path: string): number | null {
    const value = getPath(store.state, path);
    return typeof value === "number" ? value : null;
  }

  function label(view: CapabilityView): string {
    return labelFor(view.capability.label_key);
  }

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const value = path ? getPath(store.state, path) : undefined;
    return value === undefined || value === null ? "-" : String(value);
  }

  function rows(view: CapabilityView): CapabilityView[] {
    return groupChildren(store.capabilities, view.capability.id);
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }

  function isControl(view: CapabilityView): boolean {
    const kind = view.capability.kind.kind;
    return kind === "slider" || kind === "toggle" || kind === "enum";
  }

  function bpmValue(): string {
    if (bpmDraft !== null) {
      return bpmDraft;
    }
    return bpm === null ? "" : String(bpm + 40);
  }

  function previewBpm(event: Event): void {
    bpmDraft = (event.currentTarget as HTMLInputElement).value;
  }

  async function commitBpm(event: Event, view: CapabilityView): Promise<void> {
    const input = event.currentTarget as HTMLInputElement;
    const status = availability(view);
    let sent = false;
    if (status.available) {
      // the input shows the UI value, the wire value is 40 lower
      sent = await store.setCapability(
        view.capability.id,
        { type: "integer", data: parseBpm(input.value) },
        false,
      );
    }
    bpmDraft = null;
    if (!sent) {
      // the write may fail, so pull the field back to whatever the state now says
      input.value = bpm === null ? "" : String(bpm + 40);
    }
  }
</script>

<section class="panel">
  <h2>{m.tools_title()}</h2>

  {#if sections.length === 0}
    <p class="muted">{m.tools_missing()}</p>
  {:else}
    {#each sections as section (section.capability.id)}
      <section class="group">
        <h3>{label(section)}</h3>
        <div class="controls">
          {#each rows(section) as view (view.capability.id)}
            {#if view.capability.id === "tools.bpm"}
              {@const status = availability(view)}
              <div class="control bpm" class:unavailable={!status.available}>
                <div class="control-head">
                  <label for="tools-bpm">{label(view)}</label>
                  <span class="value">{bpm === null ? "-" : formatBpm(bpm)}</span>
                </div>
                <input
                  id="tools-bpm"
                  type="number"
                  min="40"
                  max="260"
                  step="1"
                  value={bpmValue()}
                  disabled={!status.available || store.busy}
                  oninput={previewBpm}
                  onchange={(event) => commitBpm(event, view)}
                />
                {#if !status.available && status.reason}
                  <p class="reason">{labelFor(`reason.${status.reason}`)}</p>
                {/if}
              </div>
            {:else if isControl(view)}
              <Control {view} {store} />
            {:else}
              {@const status = availability(view)}
              <div
                class="readout"
                class:unavailable={!status.available}
                title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
              >
                <span class="name">{label(view)}</span>
                <span class="value">{display(view)}</span>
              </div>
            {/if}
          {/each}
        </div>
      </section>
    {/each}
  {/if}
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    max-width: 720px;
  }

  h2 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  h3 {
    margin: 0 0 0.5rem;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
  }

  .group {
    display: flex;
    flex-direction: column;
  }

  .controls {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 0.5rem;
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

  input[type="number"] {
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

  .readout {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.45rem 0.65rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .readout.unavailable {
    opacity: 0.6;
  }

  .readout .value {
    color: inherit;
    font-weight: 600;
  }

  .name {
    color: var(--text-muted);
    font-size: 0.85rem;
  }
</style>
