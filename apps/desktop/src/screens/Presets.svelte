<script lang="ts">
  import { onMount } from "svelte";
  import FactoryPanel from "../components/FactoryPanel.svelte";
  import LibraryPanel from "../components/LibraryPanel.svelte";
  import type { PresetGridSpec } from "../lib/api/PresetGridSpec";
  import { actionAvailability } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { validPresetName } from "../lib/preset_name";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  let bank = $state(0);
  let picked = $state<number | null>(null);
  let renaming = $state(false);
  let renameTarget = $state<number | null>(null);
  let draftName = $state("");
  let pulling = $state(false);

  const grid = $derived(store.capabilities.find((view) => view.capability.id === "preset.grid"));

  const gridSpec = $derived(readGridSpec());
  const banks = $derived(gridSpec?.banks ?? 4);
  const perBank = $derived(gridSpec?.presets_per_bank ?? 5);
  const nameMaxLen = $derived(gridSpec?.name_max_len ?? 16);

  const bankIndexes = $derived(Array.from({ length: banks }, (_, index) => index));
  const presetIndexes = $derived(Array.from({ length: perBank }, (_, index) => index));

  const selectAction = $derived(grid?.actions.select ?? null);
  const renameAction = $derived(grid?.actions.rename ?? null);
  const selectAvailability = $derived(
    selectAction
      ? actionAvailability(selectAction, store.hardwareVerified, store.state, store.missing)
      : null,
  );
  const renameAvailability = $derived(
    renameAction
      ? actionAvailability(renameAction, store.hardwareVerified, store.state, store.missing)
      : null,
  );

  const selected = $derived(selectedForBank());

  const pullTarget = $derived(picked ?? selected);
  const target = $derived(
    pullTarget === null || !grid ? null : { bank, preset: pullTarget },
  );
  const pullName = $derived(pullTarget === null ? "" : nameFor(pullTarget));

  const pullAvailable = $derived(
    store.libraryAvailable &&
      target !== null &&
      !!selectAvailability?.available &&
      store.connected &&
      store.hardwareVerified &&
      !store.busy,
  );

  onMount(() => {
    void store.refreshState();
    void store.refreshPresets();
  });

  function readGridSpec(): PresetGridSpec | null {
    const view = grid;
    if (!view) {
      return null;
    }
    const kind = view.capability.kind;
    return kind.kind === "preset_grid" ? kind : null;
  }

  function selectedForBank(): number | null {
    const presets = getPath(store.state, "tone_set.presets");
    if (!Array.isArray(presets)) {
      return null;
    }
    const value = presets[bank];
    return typeof value === "number" ? value : null;
  }

  function nameFor(preset: number): string {
    return (
      store.presets.find((entry) => entry.bank === bank && entry.preset === preset)?.name ??
      `#${preset + 1}`
    );
  }

  function chooseBank(index: number): void {
    bank = index;
    picked = null;
  }

  async function select(): Promise<void> {
    if (picked === null || !selectAvailability?.available) {
      return;
    }
    await store.selectPreset(bank, picked);
  }

  async function pullPreset(): Promise<void> {
    if (!pullAvailable) {
      pulling = false;
      return;
    }
    if (pullTarget === null || !selectAvailability?.available) {
      return;
    }
    const pulled = await store.pullPreset(bank, pullTarget);
    if (pulled) {
      pulling = false;
    }
  }

  function openRename(): void {
    const chosen = picked ?? selected;
    if (chosen === null || !renameAvailability?.available) {
      return;
    }
    store.clearError();
    renameTarget = chosen;
    draftName = nameFor(chosen);
    renaming = true;
  }

  function closeRename(): void {
    renaming = false;
    renameTarget = null;
  }

  async function saveRename(): Promise<void> {
    if (renameTarget === null || !validPresetName(draftName)) {
      return;
    }
    const renamed = await store.renamePreset(bank, renameTarget, draftName);
    if (renamed) {
      closeRename();
    }
  }
</script>

<section class="panel">
  <div class="title-row">
    <h2>{m.preset_title()}</h2>
    <button onclick={() => store.refreshPresets()} disabled={store.busy}>
      {m.app_refresh()}
    </button>
  </div>

  {#if !grid}
    <p class="muted">{m.device_missing_paths()}</p>
  {:else}
    <div class="banks" role="tablist" aria-label={m.preset_bank()}>
      {#each bankIndexes as index (index)}
        <button
          role="tab"
          aria-selected={bank === index}
          class:active={bank === index}
          onclick={() => chooseBank(index)}
        >
          {m.preset_bank()} {index + 1}
        </button>
      {/each}
    </div>

    <div class="tiles">
      {#each presetIndexes as preset (preset)}
        <button
          class="tile"
          class:current={selected === preset}
          class:picked={picked === preset}
          aria-pressed={picked === preset}
          onclick={() => (picked = preset)}
        >
          <span class="index">{preset + 1}</span>
          <span class="name">{nameFor(preset)}</span>
          {#if selected === preset}
            <span class="marker" aria-hidden="true"></span>
          {/if}
        </button>
      {/each}
    </div>

    <div class="actions">
      <button onclick={select} disabled={!selectAvailability?.available || picked === null || store.busy}>
        {m.preset_select()}
      </button>
      <button
        onclick={openRename}
        disabled={!renameAvailability?.available || (picked ?? selected) === null || store.busy}
      >
        {m.preset_rename()}
      </button>
      <button
        onclick={() => (pulling = true)}
        disabled={store.busy || !pullAvailable}
      >
        {m.library_pull()}
      </button>
    </div>

    {#if selectAvailability && !selectAvailability.available && selectAvailability.reason}
      <p class="reason">{labelFor(`reason.${selectAvailability.reason}`)}</p>
    {/if}
    {#if renameAvailability && !renameAvailability.available && renameAvailability.reason}
      <p class="reason">{labelFor(`reason.${renameAvailability.reason}`)}</p>
    {/if}
  {/if}
</section>

<LibraryPanel store={store} target={target} {pullAvailable} />

<FactoryPanel {store} />

{#if renaming && renameTarget !== null}
  <div class="backdrop" role="presentation">
    <div class="modal" role="dialog" aria-modal="true" aria-label={m.preset_rename()}>
      <h3>{m.preset_rename()}</h3>
      <p class="muted">{m.preset_confirm()}</p>
      <label class="field">
        <span>{m.preset_name()}</span>
        <input type="text" maxlength={nameMaxLen} bind:value={draftName} />
      </label>
      {#if draftName.length > 0 && !validPresetName(draftName)}
        <p class="reason">{m.preset_invalid_name()}</p>
      {/if}
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={closeRename}>{m.preset_cancel()}</button>
        <button class="primary" disabled={!validPresetName(draftName) || store.busy} onclick={saveRename}>
          {m.preset_save()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if pulling && pullTarget !== null}
  <div class="backdrop" role="presentation">
    <div class="modal" role="dialog" aria-modal="true" aria-label={m.library_pull()}>
      <h3>{m.library_pull()}</h3>
      <p class="muted">
        {pullTarget === selected
          ? m.library_pull_confirm_active({
              name: pullName,
              bank: String(bank + 1),
              preset: String(pullTarget + 1),
            })
          : m.library_pull_confirm({
              name: pullName,
              bank: String(bank + 1),
              preset: String(pullTarget + 1),
            })}
      </p>
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={() => (pulling = false)}>{m.library_cancel()}</button>
        <button class="primary" disabled={store.busy || !pullAvailable} onclick={pullPreset}>
          {m.library_pull()}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
    max-width: 720px;
  }

  .title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  h2 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  h3 {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
  }

  .banks {
    display: flex;
    gap: 0.4rem;
  }

  .banks button.active {
    border-color: var(--accent);
    background: var(--surface-muted);
  }

  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(120px, 1fr));
    gap: 0.5rem;
  }

  .tile {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 0.2rem;
    min-height: 3.4rem;
    text-align: left;
  }

  .tile.current {
    border-color: var(--accent);
  }

  .tile.picked {
    background: var(--surface-muted);
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .index {
    color: var(--text-muted);
    font-size: 0.75rem;
  }

  .name {
    overflow-wrap: anywhere;
    font-weight: 600;
  }

  .marker {
    position: absolute;
    top: 0.4rem;
    right: 0.4rem;
    width: 0.45rem;
    height: 0.45rem;
    border-radius: 999px;
    background: var(--accent);
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .primary {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-text);
  }

  .reason {
    margin: 0;
    color: var(--danger);
    font-size: 0.82rem;
  }

  .backdrop {
    position: fixed;
    inset: 0;
    display: grid;
    place-items: center;
    padding: 1rem;
    background: rgb(0 0 0 / 0.45);
  }

  .modal {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    width: min(420px, 100%);
    padding: 1rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
  }

  .field input {
    font: inherit;
    color: inherit;
    background: var(--surface-muted);
    border: 1px solid var(--border);
    border-radius: var(--radius);
    padding: 0.45rem 0.6rem;
  }
</style>
