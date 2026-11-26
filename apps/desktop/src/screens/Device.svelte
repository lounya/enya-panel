<script lang="ts">
  import { onMount } from "svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const groups = ["device", "settings"];

  onMount(() => {
    void store.refreshState();
  });

  function rows(id: string): CapabilityView[] {
    return groupChildren(store.capabilities, id);
  }

  function groupLabel(id: string): string {
    const view = store.capabilities.find((candidate) => candidate.capability.id === id);
    return labelFor(view?.capability.label_key ?? `capability.${id}`);
  }

  function display(view: CapabilityView, raw: unknown): string {
    if (raw === undefined || raw === null) {
      return "-";
    }
    const kind = view.capability.kind;
    if (kind.kind === "readout" && kind.format === "percent") {
      return `${raw}%`;
    }
    return String(raw);
  }

  function missingPaths(): string[] {
    return [...new Set(store.missing.flatMap((issue) => issue.paths))];
  }
</script>

<section class="panel">
  <h2>{m.device_title()}</h2>

  <p class="muted">
    {store.device?.name ?? m.device_unknown()}
    {#if store.profileId}
      <span class="profile">{store.profileId}</span>
    {/if}
  </p>

  {#if !store.hardwareVerified}
    <p class="banner" role="status">{m.device_unverified()}</p>
  {/if}

  {#each groups as id (id)}
    {@const children = rows(id)}
    {#if children.length > 0}
      <section class="group">
        <h3>{groupLabel(id)}</h3>
        <div class="readouts">
          {#each children as view (view.capability.id)}
            {@const availability = capabilityAvailability(view, store.hardwareVerified, store.state, store.missing)}
            {@const path = view.required_state_paths[0]}
            {@const raw = path ? getPath(store.state, path) : undefined}
            <div
              class="readout"
              class:unavailable={!availability.available}
              title={availability.reason ? labelFor(`reason.${availability.reason}`) : undefined}
            >
              <span class="name">{labelFor(view.capability.label_key)}</span>
              <span class="value">{display(view, raw)}</span>
            </div>
          {/each}
        </div>
      </section>
    {/if}
  {/each}

  {#if missingPaths().length > 0}
    <section class="group">
      <h3>{m.device_missing_paths()}</h3>
      <ul class="missing">
        {#each missingPaths() as path (path)}
          <li><code>{path}</code></li>
        {/each}
      </ul>
    </section>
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

  .profile {
    margin-left: 0.5rem;
    padding: 0.1rem 0.45rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    font-size: 0.75rem;
  }

  .banner {
    margin: 0;
    padding: 0.6rem 0.85rem;
    border: 1px solid var(--accent);
    border-radius: var(--radius);
    background: var(--surface-muted);
  }

  .group {
    display: flex;
    flex-direction: column;
  }

  .readouts {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 0.5rem;
  }

  .readout {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.5rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .readout.unavailable {
    opacity: 0.6;
  }

  .name {
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .value {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  .missing {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .missing code {
    padding: 0.15rem 0.4rem;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--surface-muted);
    font-size: 0.78rem;
  }
</style>
