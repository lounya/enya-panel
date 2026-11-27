<script lang="ts">
  import { onMount } from "svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const eqChannels = ["tone.eq.guitar", "tone.eq.voice", "tone.eq.bluetooth"];
  let activeEq = $state(eqChannels[0]);

  const eqViews = $derived(
    eqChannels
      .map((id) => store.capabilities.find((view) => view.capability.id === id))
      .filter((view): view is CapabilityView => view !== undefined),
  );
  const eqControls = $derived(groupChildren(store.capabilities, activeEq));
  const effectCards = $derived(groupChildren(store.capabilities, "tone.effects"));
  const effectsLabel = $derived(
    labelFor(
      store.capabilities.find((view) => view.capability.id === "tone.effects")?.capability.label_key ??
        "capability.tone.effects",
    ),
  );

  onMount(() => {
    void store.refreshTone();
  });

  function label(view: CapabilityView): string {
    return labelFor(view.capability.label_key);
  }

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const value = path ? getPath(store.state, path) : undefined;
    return value === undefined || value === null ? "-" : String(value);
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }
</script>

<section class="panel">
  <h2>{m.tone_title()}</h2>

  {#if eqViews.length === 0}
    <p class="muted">{m.tone_missing()}</p>
  {:else}
    <div class="tabs" role="tablist">
      {#each eqViews as view (view.capability.id)}
        <button
          role="tab"
          aria-selected={activeEq === view.capability.id}
          class:active={activeEq === view.capability.id}
          onclick={() => (activeEq = view.capability.id)}
        >
          {label(view)}
        </button>
      {/each}
    </div>

    <div class="readouts eq" role="tabpanel">
      {#each eqControls as view (view.capability.id)}
        {@const status = availability(view)}
        <div
          class="readout"
          class:unavailable={!status.available}
          title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
        >
          <span class="name">{label(view)}</span>
          <span class="value">{display(view)}</span>
        </div>
      {:else}
        <p class="muted">{m.tone_missing()}</p>
      {/each}
    </div>
  {/if}

  <h3>{effectsLabel}</h3>
  <div class="cards">
    {#each effectCards as card (card.capability.id)}
      <section class="card">
        <h4>{label(card)}</h4>
        <div class="readouts">
          {#each groupChildren(store.capabilities, card.capability.id) as view (view.capability.id)}
            {@const status = availability(view)}
            <div
              class="readout"
              class:unavailable={!status.available}
              title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
            >
              <span class="name">{label(view)}</span>
              <span class="value">{display(view)}</span>
            </div>
          {/each}
        </div>
      </section>
    {:else}
      <p class="muted">{m.tone_missing()}</p>
    {/each}
  </div>
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    max-width: 960px;
  }

  h2 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  h3 {
    margin: 0.5rem 0 0;
    font-size: 1rem;
    font-weight: 600;
  }

  h4 {
    margin: 0 0 0.5rem;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
  }

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .tabs button {
    border-color: transparent;
    background: var(--surface-muted);
  }

  .tabs button.active {
    border-color: var(--border);
    background: var(--surface);
    font-weight: 600;
  }

  .readouts {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 0.4rem;
  }

  .readout {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .readout.unavailable {
    opacity: 0.6;
  }

  .name {
    color: var(--text-muted);
    font-size: 0.82rem;
  }

  .value {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 0.75rem;
  }

  .card {
    padding: 0.75rem 0.85rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-muted);
  }
</style>
