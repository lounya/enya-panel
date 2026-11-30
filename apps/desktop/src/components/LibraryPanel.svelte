<script lang="ts">
  import { onMount } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import type { LibraryPresetSummary } from "../lib/api/LibraryPresetSummary";
  import { trapFocus } from "../lib/focus_trap";
  import { m } from "../lib/paraglide/messages.js";
  import { validPresetName } from "../lib/preset_name";
  import type { PanelStore } from "../lib/store.svelte";

  let {
    store,
    target,
    pullAvailable,
  }: {
    store: PanelStore;
    target: { bank: number; preset: number } | null;
    pullAvailable: boolean;
  } = $props();

  let renaming = $state(false);
  let renameTarget = $state<LibraryPresetSummary | null>(null);
  let draftName = $state("");
  let deleting = $state<LibraryPresetSummary | null>(null);
  let pushing = $state<LibraryPresetSummary | null>(null);
  let selected = $state<string[]>([]);
  let message = $state<string | null>(null);
  let creating = $state(false);
  let newName = $state("");
  let nameModal = $state<HTMLElement | null>(null);
  let newPresetButton = $state<HTMLButtonElement | null>(null);

  const pushDisabled = $derived(
    target === null ||
      !store.connected ||
      !store.hardwareVerified ||
      store.busy ||
      !store.libraryAvailable,
  );

  onMount(() => {
    void store.refreshLibrary();
  });

  function toggleSelected(id: string): void {
    selected = selected.includes(id)
      ? selected.filter((candidate) => candidate !== id)
      : [...selected, id];
  }

  function sourceLabel(preset: LibraryPresetSummary): string {
    const source = preset.source;
    if (!source) {
      return "-";
    }
    const device = source.device_name ?? source.device_id;
    return `${source.bank + 1}:${source.preset + 1} ${device}`;
  }

  function pushLabel(): string {
    return target
      ? m.library_push_to({
          bank: String(target.bank + 1),
          preset: String(target.preset + 1),
        })
      : m.library_push();
  }

  function openRename(preset: LibraryPresetSummary): void {
    store.clearError();
    renameTarget = preset;
    draftName = preset.name;
    renaming = true;
  }

  function closeRename(): void {
    renaming = false;
    renameTarget = null;
  }

  function openCreate(): void {
    store.clearError();
    newName = "";
    creating = true;
  }

  function closeCreate(): void {
    if (store.busy) {
      return;
    }
    creating = false;
    if (!newPresetButton?.disabled) {
      newPresetButton?.focus();
    }
  }

  $effect(() => {
    if (!creating) {
      return;
    }
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        closeCreate();
      }
    };
    window.addEventListener("keydown", onKeydown);
    return () => window.removeEventListener("keydown", onKeydown);
  });

  async function createPreset(): Promise<void> {
    if (!validPresetName(newName) || !store.libraryAvailable) {
      return;
    }
    const created = await store.startNewLibraryPreset(newName);
    if (created) {
      creating = false;
    }
  }

  async function saveRename(): Promise<void> {
    if (!renameTarget || !validPresetName(draftName)) {
      return;
    }
    const renamed = await store.renameLibraryPreset(renameTarget.id, draftName);
    if (renamed) {
      closeRename();
    }
  }

  async function deletePreset(): Promise<void> {
    if (!deleting) {
      return;
    }
    const preset = deleting;
    const deleted = await store.deleteLibraryPreset(preset.id);
    if (deleted) {
      selected = selected.filter((id) => id !== preset.id);
      deleting = null;
    }
  }

  async function pushPreset(): Promise<void> {
    if (!pushing || !target || pushDisabled) {
      return;
    }
    const pushed = await store.pushPreset(
      pushing.id,
      target.bank,
      target.preset,
    );
    if (pushed) {
      pushing = null;
    }
  }

  async function importFile(): Promise<void> {
    message = null;
    const path = await open({
      multiple: false,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof path !== "string") {
      return;
    }
    const result = await store.importLibrary(path);
    if (result) {
      message = m.library_imported({
        imported: String(result.imported),
        renamed: String(result.renamed),
      });
    }
  }

  async function exportFile(): Promise<void> {
    message = null;
    const path = await save({
      defaultPath: "enya-presets.json",
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof path !== "string") {
      return;
    }
    const ids = selected.length > 0 ? selected : null;
    const exported = await store.exportLibrary(path, ids, true);
    if (exported !== null) {
      message = m.library_exported({ count: String(exported) });
    } else if (store.errorReason === "library.too_large") {
      message = m.library_export_too_large();
    }
  }
</script>

<section class="panel">
  <div class="title-row">
    <h2>{m.library_title()}</h2>
    <div class="actions">
      {#if store.busy}
        <span class="busy">{m.library_busy()}</span>
      {/if}
      <button
        data-library-new
        bind:this={newPresetButton}
        onclick={openCreate}
        disabled={store.busy || !store.libraryAvailable}
      >
        {m.library_new_preset()}
      </button>
      <button onclick={importFile} disabled={store.busy || !store.libraryAvailable}>
        {m.library_import()}
      </button>
      <button onclick={exportFile} disabled={store.busy || !store.libraryAvailable}>
        {selected.length > 0 ? m.library_export_selected() : m.library_export_all()}
      </button>
    </div>
  </div>

  {#if message}
    <p class="notice">{message}</p>
  {/if}
  {#if store.libraryNotice}
    <p class="notice">{store.libraryNotice}</p>
  {/if}
  {#if store.errorText}
    <p class="reason">{store.errorText}</p>
  {/if}

  {#if !store.libraryAvailable}
    <p class="reason">
      {#if store.libraryLoading || !store.libraryErrorText}
        {m.library_loading()}
      {:else}
        {store.libraryErrorText}
      {/if}
    </p>
    <button
      disabled={store.libraryLoading}
      onclick={() => void store.refreshLibrary()}
    >
      {m.library_retry()}
    </button>
  {/if}

  {#if store.library.length === 0 && store.libraryAvailable}
    {#if pullAvailable}
      <p class="muted">{m.library_empty_pull()}</p>
    {:else}
      <p class="muted">{m.library_empty_no_pull()}</p>
    {/if}
  {:else if store.library.length > 0}
    <ul class="rows">
      {#each store.library as preset (preset.id)}
        <li class="row">
          <label class="select">
            <input
              type="checkbox"
              aria-label={m.library_select_for_export()}
              checked={selected.includes(preset.id)}
              onchange={() => toggleSelected(preset.id)}
            />
          </label>

          <div class="details">
            <span class="name">{preset.name}</span>
            <div class="meta">
              <span class="field-label">{m.library_source()}</span>
              <span>{sourceLabel(preset)}</span>
              <span class="field-label">{m.library_updated()}</span>
              <span>{preset.updated_at}</span>
            </div>
            <time class="muted" datetime={preset.captured_at ?? undefined}>
              {preset.captured_at ?? "-"}
            </time>
          </div>

          <div class="actions">
            <button disabled={pushDisabled} onclick={() => (pushing = preset)}>
              {pushLabel()}
            </button>
            <button
              disabled={store.busy || !store.libraryAvailable}
              onclick={() => void store.openLibraryEditor(preset.id)}
            >
              {m.library_edit()}
            </button>
            <button
              disabled={store.busy || !store.libraryAvailable}
              onclick={() => openRename(preset)}
            >
              {m.library_rename()}
            </button>
            <button
              disabled={store.busy || !store.libraryAvailable}
              onclick={() => void store.copyLibraryPreset(preset.id)}
            >
              {m.library_copy()}
            </button>
            <button
              disabled={store.busy || !store.libraryAvailable}
              onclick={() => (deleting = preset)}
            >
              {m.library_delete()}
            </button>
          </div>
        </li>
      {/each}
    </ul>

    {#if store.libraryFetched < store.libraryTotal}
      <div class="actions">
        <button onclick={() => store.loadMoreLibrary()} disabled={store.libraryLoading}>
          {m.library_load_more()}
        </button>
      </div>
    {/if}
  {/if}
</section>

{#if renaming && renameTarget}
  <div class="backdrop" role="presentation">
    <div class="modal" role="dialog" aria-modal="true" aria-label={m.library_rename()}>
      <h3>{m.library_rename()}</h3>
      <label class="field">
        <span>{m.library_name()}</span>
        <input type="text" maxlength={16} bind:value={draftName} />
      </label>
      {#if draftName.length > 0 && !validPresetName(draftName)}
        <p class="reason">{m.preset_invalid_name()}</p>
      {/if}
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={closeRename}>{m.library_cancel()}</button>
        <button class="primary" disabled={!validPresetName(draftName) || store.busy} onclick={saveRename}>
          {m.library_save()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if deleting}
  <div class="backdrop" role="presentation">
    <div class="modal" role="dialog" aria-modal="true" aria-label={m.library_delete()}>
      <h3>{m.library_delete()}</h3>
      <p class="muted">{m.library_confirm_delete({ name: deleting.name })}</p>
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={() => (deleting = null)}>{m.library_cancel()}</button>
        <button class="primary" disabled={store.busy} onclick={deletePreset}>
          {m.library_delete()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if pushing && target}
  <div class="backdrop" role="presentation">
    <div class="modal" role="dialog" aria-modal="true" aria-label={m.library_push()}>
      <h3>{m.library_push()}</h3>
      <p class="muted">
        {m.library_push_confirm({
          bank: String(target.bank + 1),
          preset: String(target.preset + 1),
          name: pushing.name,
        })}
      </p>
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={() => (pushing = null)}>{m.library_cancel()}</button>
        <button class="primary" disabled={pushDisabled} onclick={pushPreset}>
          {m.library_push()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if creating}
  <div class="backdrop" role="presentation">
    <div class="modal" bind:this={nameModal} use:trapFocus role="dialog" aria-modal="true" aria-label={m.library_new_preset()}>
      <h3>{m.library_new_preset()}</h3>
      <label class="field">
        <span>{m.library_name()}</span>
        <input type="text" maxlength={16} bind:value={newName} />
      </label>
      {#if newName.length > 0 && !validPresetName(newName)}
        <p class="reason">{m.preset_invalid_name()}</p>
      {/if}
      {#if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}
      <div class="actions">
        <button onclick={closeCreate} disabled={store.busy}>{m.library_cancel()}</button>
        <button
          class="primary"
          disabled={!validPresetName(newName) || store.busy || !store.libraryAvailable}
          onclick={createPreset}
        >
          {m.library_save()}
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
    margin-top: 1.25rem;
  }

  .title-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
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

  .notice {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .busy {
    color: var(--text-muted);
    font-size: 0.82rem;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    align-items: flex-start;
    gap: 0.6rem;
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .select {
    display: flex;
    align-items: center;
    padding-top: 0.15rem;
  }

  .select input {
    width: 1.05rem;
    height: 1.05rem;
    accent-color: var(--accent);
  }

  .details {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 0.2rem;
    min-width: 0;
  }

  .name {
    overflow-wrap: anywhere;
    font-weight: 600;
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 0.35rem;
    color: var(--text-muted);
    font-size: 0.8rem;
  }

  .field-label {
    font-weight: 500;
  }

  .details time {
    font-size: 0.78rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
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
