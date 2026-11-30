<script lang="ts">
  import { onMount } from "svelte";
  import ToneControls from "../components/ToneControls.svelte";
  import { capabilityAvailability } from "../lib/availability";
  import { m } from "../lib/paraglide/messages.js";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const bank = $derived(store.state?.tone_set?.bank ?? null);
  const preset = $derived(readPreset());
  const presetName = $derived(readPresetName());

  onMount(() => {
    void store.refreshToneScreen();
  });

  function readPreset(): number | null {
    const toneSet = store.state?.tone_set;
    if (!toneSet) {
      return null;
    }
    const value = toneSet.presets[toneSet.bank];
    return typeof value === "number" ? value : null;
  }

  function readPresetName(): string {
    if (bank === null || preset === null) {
      return "-";
    }
    return (
      store.presets.find((entry) => entry.bank === bank && entry.preset === preset)?.name ??
      `#${preset + 1}`
    );
  }
</script>

<section class="panel">
  <h2>{m.tone_title()}</h2>

  <div class="preset-head">
    <div class="preset-chip">
      <span class="name">{m.tone_preset_bank()}</span>
      <span class="value">{bank === null ? "-" : bank + 1}</span>
    </div>
    <div class="preset-chip">
      <span class="name">{m.tone_preset_slot()}</span>
      <span class="value">{preset === null ? "-" : preset + 1}</span>
    </div>
    <div class="preset-chip">
      <span class="name">{m.tone_preset_name()}</span>
      <span class="value">{presetName}</span>
    </div>
  </div>
  <p class="notice">{m.tone_apply_notice()}</p>

  <ToneControls
    capabilities={store.capabilities}
    state={store.state}
    busy={store.busy}
    disabled={(view) =>
      capabilityAvailability(view, store.hardwareVerified, store.state, store.missing)}
    store={store}
    showCloneEq={true}
    showVoiceReverb={false}
    showAllFxFields={false}
  />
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

  .preset-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .preset-chip {
    display: flex;
    align-items: baseline;
    gap: 0.5rem;
    padding: 0.4rem 0.65rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-muted);
  }

  .notice {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.85rem;
  }
</style>
