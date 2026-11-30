<script lang="ts">
  import { onMount } from "svelte";
  import { trapFocus } from "../lib/focus_trap";
  import { invalidToneReason, labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { validPresetName } from "../lib/preset_name";
  import type { PanelStore } from "../lib/store.svelte";
  import ToneControls from "./ToneControls.svelte";

  let { store }: { store: PanelStore } = $props();

  const editor = $derived(store.libraryEditor);
  const loadError = $derived(store.libraryEditorError);
  const loading = $derived(store.libraryEditorLoading);
  const invalid = $derived(store.libraryEditorInvalid);
  const canSave = $derived(store.libraryEditorCanSave);
  const profileSource = $derived(
    editor ? labelFor(`library_profile_source_${editor.profileSource}`) : "",
  );

  let confirmingClose = $state(false);
  let confirmingReload = $state(false);
  let savingAsNew = $state(false);
  let newName = $state("");
  let root = $state<HTMLElement | null>(null);
  let modalRoot = $state<HTMLElement | null>(null);
  let cancelButton = $state<HTMLButtonElement | null>(null);
  let saveButton = $state<HTMLButtonElement | null>(null);

  function focusCancel(): void {
    cancelButton?.focus();
  }

  function focusableIn(node: HTMLElement | null): HTMLElement[] {
    if (!node) {
      return [];
    }
    return Array.from(
      node.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.getClientRects().length > 0);
  }

  function focusable(): HTMLElement[] {
    return focusableIn(root);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      if (loadError) {
        store.discardLibraryDraft();
        return;
      }
      if (loading && !editor) {
        store.discardLibraryDraft();
        return;
      }
      if (editor?.busy) {
        return;
      }
      if (savingAsNew) {
        savingAsNew = false;
        focusCancel();
        return;
      }
      if (confirmingClose) {
        confirmingClose = false;
        focusCancel();
        return;
      }
      if (confirmingReload) {
        confirmingReload = false;
        focusCancel();
        return;
      }
      requestClose();
      return;
    }
    if (event.key !== "Tab") {
      return;
    }
    const scope =
      confirmingClose || confirmingReload || savingAsNew ? modalRoot : root;
    const items = focusableIn(scope);
    if (items.length === 0) {
      event.preventDefault();
      return;
    }
    const first = items[0];
    const last = items[items.length - 1];
    const outside = !scope?.contains(document.activeElement);
    if (event.shiftKey && (outside || document.activeElement === first)) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (outside || document.activeElement === last)) {
      event.preventDefault();
      first.focus();
    }
  }

  onMount(() => {
    window.addEventListener("keydown", onKeydown);
    focusInitial();
    return () => {
      window.removeEventListener("keydown", onKeydown);
      queueMicrotask(() => {
        const opener = store.libraryEditorOpener;
        const target = opener?.isConnected
          ? opener
          : document.querySelector<HTMLElement>("[data-library-new]");
        target?.focus();
      });
    };
  });

  let lastFocusKey: string | null = null;

  $effect(() => {
    const key = editor
      ? `editor:${editor.isNew ? "new" : (editor.preset?.id ?? "")}`
      : loadError
        ? `error:${loadError.presetId}`
        : loading
          ? "loading"
          : null;
    if (key === null) {
      lastFocusKey = null;
      return;
    }
    if (key !== lastFocusKey) {
      lastFocusKey = key;
      focusInitial();
    }
  });

  function focusInitial(): void {
    const body = root?.querySelector<HTMLElement>(".body");
    const control = body ? focusableIn(body)[0] : null;
    const fallback =
      saveButton && !saveButton.disabled ? saveButton : focusable()[0];
    (control ?? fallback)?.focus();
  }

  function fieldLabel(capabilityId: string): string {
    const view = editor?.capabilities.find(
      (candidate) => candidate.capability.id === capabilityId,
    );
    return view ? labelFor(view.capability.label_key) : capabilityId;
  }

  function requestClose(): void {
    if (!editor || editor.busy) {
      return;
    }
    if (editor.dirty) {
      confirmingClose = true;
      return;
    }
    store.discardLibraryDraft();
  }

  function requestReload(): void {
    if (!editor || editor.busy) {
      return;
    }
    if (editor.dirty) {
      confirmingReload = true;
      return;
    }
    void store.reloadLibraryEditor();
  }

  async function save(): Promise<void> {
    if (!editor || !canSave) {
      return;
    }
    if (editor.isNew) {
      await store.createLibraryPreset();
    } else {
      await store.saveLibraryDraft();
    }
  }

  async function saveAsNew(): Promise<void> {
    if (!validPresetName(newName)) {
      return;
    }
    const saved = await store.saveDraftAsNew(newName);
    if (saved) {
      savingAsNew = false;
    }
  }
</script>

{#if loading && !editor && !loadError}
  <div
    class="overlay"
    bind:this={root}
    role="dialog"
    aria-modal="true"
    aria-label={m.library_editor_loading()}
  >
    <div class="editor">
      <p class="muted">{m.library_editor_loading()}</p>
      <div class="actions">
        <button onclick={() => store.discardLibraryDraft()}>
          {m.library_cancel()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if loadError}
  <div
    class="overlay"
    bind:this={root}
    role="dialog"
    aria-modal="true"
    aria-labelledby="library-editor-load-error"
  >
    <div class="editor">
      <h2 id="library-editor-load-error">{m.library_editor_load_failed()}</h2>
      <p class="reason">{loadError.message}</p>
      <div class="actions">
        <button
          onclick={() => void store.retryLibraryEditor()}
          disabled={store.busy}
        >
          {m.library_editor_retry()}
        </button>
        <button onclick={() => store.discardLibraryDraft()}>
          {m.library_cancel()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if editor}
  <div
    class="overlay"
    bind:this={root}
    role="dialog"
    aria-modal="true"
    aria-labelledby="library-editor-title"
  >
    <div class="editor">
      <header>
        <div>
          <h2 id="library-editor-title">
            {editor.name}
          </h2>
          <p class="meta">
            {m.library_editor_profile({
              profile: editor.profileId,
              source: profileSource,
            })}
          </p>
        </div>
        <div class="actions">
          <button
            bind:this={cancelButton}
            onclick={requestClose}
            disabled={editor.busy}
          >
            {m.library_cancel()}
          </button>
          <button
            class="primary"
            bind:this={saveButton}
            onclick={save}
            disabled={!canSave}
          >
            {m.library_save()}
          </button>
        </div>
      </header>

      <p class="notice">{m.library_editor_not_preview()}</p>

      {#if editor.error}
        <p class="reason">{editor.error}</p>
      {:else if store.errorText}
        <p class="reason">{store.errorText}</p>
      {/if}

      {#if editor.error && (editor.errorReason === "library.conflict" || editor.errorReason === "library.not_found" || editor.errorReason === "library.possibly_saved" || editor.errorReason === "library.possibly_created")}
        <div class="actions">
          {#if editor.errorReason === "library.conflict" || editor.errorReason === "library.possibly_saved"}
            <button onclick={requestReload} disabled={editor.busy}>
              {m.library_editor_reload()}
            </button>
          {/if}
          <button
            disabled={editor.busy}
            onclick={() => {
              newName = editor.name;
              savingAsNew = true;
            }}
          >
            {m.library_editor_save_as_new()}
          </button>
        </div>
      {/if}

      {#if invalid.length > 0}
        <div class="invalid">
          <p>{m.library_editor_invalid_title()}</p>
          <ul>
            {#each invalid as field (field.path)}
              <li>
                {fieldLabel(field.capabilityId)}:
                {invalidToneReason(field.reason)}
              </li>
            {/each}
          </ul>
        </div>
      {/if}

      <div class="body">
        <ToneControls
          capabilities={editor.capabilities}
          state={{ tone: editor.draft }}
          busy={editor.busy || store.busy}
          disabled={() => ({ available: true })}
          onSet={(view, value) => store.setLibraryDraftValue(view, value)}
          showCloneEq={false}
          showVoiceReverb={true}
          showAllFxFields={true}
          showReset={false}
          showWarnings={true}
          invalidFields={invalid}
        />
      </div>
    </div>
  </div>
{/if}

{#if confirmingClose}
  <div class="modal-backdrop">
    <div
      class="modal"
      bind:this={modalRoot}
      use:trapFocus
      role="dialog"
      aria-modal="true"
      aria-labelledby="library-editor-close-title"
    >
      <h3 id="library-editor-close-title">{m.library_editor_unsaved_title()}</h3>
      <p class="muted">{m.library_editor_unsaved_body()}</p>
      <div class="actions">
        <button
          disabled={editor?.busy}
          onclick={() => {
            confirmingClose = false;
            focusCancel();
          }}
        >
          {m.library_editor_keep_editing()}
        </button>
        <button
          class="danger"
          disabled={editor?.busy}
          onclick={() => {
            confirmingClose = false;
            store.discardLibraryDraft();
          }}
        >
          {m.library_editor_discard()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if confirmingReload}
  <div class="modal-backdrop">
    <div
      class="modal"
      bind:this={modalRoot}
      use:trapFocus
      role="dialog"
      aria-modal="true"
      aria-labelledby="library-editor-reload-title"
    >
      <h3 id="library-editor-reload-title">{m.library_editor_unsaved_title()}</h3>
      <p class="muted">{m.library_editor_reload_body()}</p>
      <div class="actions">
        <button
          disabled={editor?.busy}
          onclick={() => {
            confirmingReload = false;
            focusCancel();
          }}
        >
          {m.library_editor_keep_editing()}
        </button>
        <button
          class="danger"
          disabled={editor?.busy}
          onclick={() => {
            confirmingReload = false;
            void store.reloadLibraryEditor();
          }}
        >
          {m.library_editor_reload()}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if savingAsNew}
  <div class="modal-backdrop">
    <div
      class="modal"
      bind:this={modalRoot}
      use:trapFocus
      role="dialog"
      aria-modal="true"
      aria-labelledby="library-editor-save-as-new-title"
    >
      <h3 id="library-editor-save-as-new-title">{m.library_editor_save_as_new()}</h3>
      <label class="field">
        <span>{m.library_name()}</span>
        <input type="text" maxlength={16} bind:value={newName} />
      </label>
      {#if !validPresetName(newName)}
        <p class="reason">{m.preset_invalid_name()}</p>
      {/if}
      {#if editor?.error}
        <p class="reason">{editor.error}</p>
      {/if}
      <div class="actions">
        <button
          disabled={editor?.busy}
          onclick={() => {
            savingAsNew = false;
            focusCancel();
          }}
        >
          {m.library_cancel()}
        </button>
        <button
          class="primary"
          disabled={!validPresetName(newName) || editor?.busy || store.busy || invalid.length > 0}
          onclick={saveAsNew}
        >
          {m.library_save()}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 50;
    display: flex;
    align-items: stretch;
    justify-content: center;
    padding: 1rem;
    background: color-mix(in srgb, var(--surface) 92%, transparent);
    overflow: auto;
  }

  .editor {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    width: min(1100px, 100%);
    padding: 1rem 1.25rem 1.5rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  header {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    justify-content: space-between;
    gap: 0.75rem;
  }

  h2,
  h3 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  .meta,
  .notice,
  .muted {
    margin: 0;
    color: var(--text-muted);
    font-size: 0.85rem;
  }

  .body {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
  }

  .reason {
    margin: 0;
    color: var(--danger);
    font-size: 0.85rem;
  }

  .invalid {
    padding: 0.6rem 0.75rem;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    color: var(--danger);
    font-size: 0.85rem;
  }

  .invalid ul {
    margin: 0.25rem 0 0;
    padding-left: 1.1rem;
  }

  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 1rem;
    background: color-mix(in srgb, black 35%, transparent);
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
    gap: 0.3rem;
  }

  .danger {
    color: var(--danger);
  }
</style>
