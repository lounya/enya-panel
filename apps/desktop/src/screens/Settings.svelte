<script lang="ts">
  import { onMount } from "svelte";
  import Control from "../components/Control.svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  type Section = {
    id: string;
    title: string;
    kind: "readout" | "control";
    rows: CapabilityView[];
  };

  let { store }: { store: PanelStore } = $props();

  const deviceInfoIds = [
    "device.name",
    "device.firmware",
    "device.boot_version",
    "device.app_version",
    "device.id",
  ];
  const wirelessIds = ["device.wireless_fs", "device.wireless_mic"];

  const settingsRows = $derived(groupChildren(store.capabilities, "settings"));
  const globalControls = $derived(groupChildren(store.capabilities, "global"));
  const lampControls = $derived(groupChildren(store.capabilities, "lamp"));
  const wirelessRows = $derived(wirelessViews());
  const deviceRows = $derived(pick(deviceInfoIds));

  const sections = $derived.by((): Section[] => {
    const all: Section[] = [
      { id: "settings", title: groupLabel("settings"), kind: "readout", rows: settingsRows },
      { id: "global", title: groupLabel("global"), kind: "control", rows: globalControls },
      { id: "lamp", title: groupLabel("lamp"), kind: "control", rows: lampControls },
      { id: "wireless", title: m.settings_wireless(), kind: "readout", rows: wirelessRows },
      { id: "device", title: m.settings_device_info(), kind: "readout", rows: deviceRows },
    ];
    return all.filter((section) => section.rows.length > 0);
  });

  onMount(() => {
    void store.refreshState();
  });

  function pick(ids: string[]): CapabilityView[] {
    return ids
      .map((id) => store.capabilities.find((view) => view.capability.id === id))
      .filter((view): view is CapabilityView => view !== undefined);
  }

  function wirelessViews(): CapabilityView[] {
    const group = groupChildren(store.capabilities, "wireless");
    // Task 21 adds the wireless group; until then the stage 2 device readouts carry the status
    return group.length > 0 ? group : pick(wirelessIds);
  }

  function groupLabel(id: string): string {
    const view = store.capabilities.find((candidate) => candidate.capability.id === id);
    return labelFor(view?.capability.label_key ?? `capability.${id}`);
  }

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const raw = path ? getPath(store.state, path) : undefined;
    if (raw === undefined || raw === null) {
      return "-";
    }
    const kind = view.capability.kind;
    if (kind.kind === "readout" && kind.format === "percent") {
      return `${raw}%`;
    }
    return String(raw);
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }
</script>

<section class="panel">
  <h2>{m.settings_title()}</h2>

  {#if sections.length === 0}
    <p class="muted">{m.settings_missing()}</p>
  {:else}
    {#each sections as section (section.id)}
      <section class="group">
        <h3>{section.title}</h3>
        {#if section.kind === "readout"}
          <div class="readouts">
            {#each section.rows as view (view.capability.id)}
              {@const status = availability(view)}
              <div
                class="readout"
                class:unavailable={!status.available}
                title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
              >
                <span class="name">{labelFor(view.capability.label_key)}</span>
                <span class="value">{display(view)}</span>
              </div>
            {/each}
          </div>
        {:else}
          <div class="controls">
            {#each section.rows as view (view.capability.id)}
              <Control {view} {store} />
            {/each}
          </div>
        {/if}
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

  .controls {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 0.5rem;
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
