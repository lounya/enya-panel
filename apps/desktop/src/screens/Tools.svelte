<script lang="ts">
  import { onMount } from "svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const sections = $derived(groupChildren(store.capabilities, "tools"));
  const bpm = $derived(store.state?.tools?.bpm ?? null);

  onMount(() => {
    void store.refreshTools();
  });

  function label(view: CapabilityView): string {
    return labelFor(view.capability.label_key);
  }

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const value = path ? getPath(store.state, path) : undefined;
    if (typeof value !== "number") {
      return "-";
    }
    // tools.bpm is a wire value, the panel shows it 40 higher
    return path === "tools.bpm" ? String(value + 40) : String(value);
  }

  function bpmLabel(): string {
    return typeof bpm === "number" ? String(bpm + 40) : "-";
  }

  function rows(view: CapabilityView): CapabilityView[] {
    return groupChildren(store.capabilities, view.capability.id).filter(
      (child) => child.required_state_paths[0] !== "tools.bpm",
    );
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }
</script>

<section class="panel">
  <h2>{m.tools_title()}</h2>

  <div class="readout bpm">
    <span class="name">{labelFor("capability.tools.bpm")}</span>
    <span class="value">{bpmLabel()}</span>
  </div>

  {#if sections.length === 0}
    <p class="muted">{m.tools_missing()}</p>
  {:else}
    {#each sections as section (section.capability.id)}
      <section class="group">
        <h3>{label(section)}</h3>
        <div class="readouts">
          {#each rows(section) as view (view.capability.id)}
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
    padding: 0.45rem 0.65rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .readout.unavailable {
    opacity: 0.6;
  }

  .bpm {
    max-width: 190px;
    background: var(--surface-muted);
  }

  .name {
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .value {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }
</style>
