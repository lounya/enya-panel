<script lang="ts">
  import { onMount, tick } from "svelte";
  import { trapFocus } from "../lib/focus_trap";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import type { FactoryBlockReason, PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  type ConfirmTarget =
    | { kind: "slot"; bank: number; preset: number; name: string }
    | { kind: "bank"; bank: number }
    | { kind: "all" };

  const bankIndexes = Array.from({ length: 4 }, (_, index) => index);
  const presetIndexes = Array.from({ length: 5 }, (_, index) => index);

  let confirming = $state<ConfirmTarget | null>(null);
  let opener = $state<HTMLButtonElement | null>(null);
  let statusNode = $state<HTMLElement | null>(null);

  const blockReason = $derived(store.factoryBlockReason);
  const restoreDisabled = $derived(
    blockReason !== null ||
      !store.factoryLoaded ||
      store.factoryLoadError !== null ||
      store.factoryRestoring !== null,
  );

  onMount(() => {
    void store.refreshFactoryPresets();
  });

  function presetAt(bank: number, preset: number) {
    return (
      store.factoryPresets.find(
        (entry) => entry.bank === bank && entry.preset === preset,
      ) ?? null
    );
  }

  function deviceSlotName(bank: number, preset: number): string | null {
    const entry = store.presets.find(
      (candidate) => candidate.bank === bank && candidate.preset === preset,
    );
    return entry?.name || null;
  }

  function reasonText(reason: FactoryBlockReason): string {
    if (reason === "profile_unverified") {
      return labelFor("reason.profile_unverified");
    }
    if (reason === "device_mismatch") {
      return labelFor("factory_reason.device_mismatch", {
        model: store.factoryDevice?.model ?? "-",
        firmware: store.factoryDevice?.firmware ?? "-",
        name: store.state?.version?.device_name ?? "-",
        version: store.state?.version?.device_version ?? "-",
      });
    }
    return labelFor(`factory_reason.${reason}`);
  }

  function openConfirm(target: ConfirmTarget, event: MouseEvent): void {
    store.clearError();
    opener = event.currentTarget as HTMLButtonElement;
    confirming = target;
  }

  function retryLoad(): void {
    store.clearError();
    void store.refreshFactoryPresets();
  }

  async function returnFocus(): Promise<void> {
    const target = opener;
    opener = null;
    await tick();
    if (target && !target.disabled) {
      target.focus();
      return;
    }
    statusNode?.focus();
  }

  async function cancelConfirm(): Promise<void> {
    if (!confirming) {
      return;
    }
    confirming = null;
    await returnFocus();
  }

  function startRestore(target: ConfirmTarget): Promise<void> {
    switch (target.kind) {
      case "slot":
        return store.restoreFactorySlot(target.bank, target.preset);
      case "bank":
        return store.restoreFactoryBank(target.bank);
      case "all":
        return store.restoreAllFactory();
    }
  }

  async function confirmRestore(): Promise<void> {
    const target = confirming;
    if (!target || restoreDisabled) {
      return;
    }
    confirming = null;
    void startRestore(target);
    await returnFocus();
  }

  function confirmText(target: ConfirmTarget): string {
    if (target.kind === "all") {
      return m.factory_confirm_all();
    }
    if (target.kind === "bank") {
      return m.factory_confirm_bank({ bank: String(target.bank + 1) });
    }
    const name = target.name;
    const bank = String(target.bank + 1);
    const slot = String(target.preset + 1);
    const current = deviceSlotName(target.bank, target.preset);
    if (current === null) {
      return m.factory_confirm_slot_unknown({ name, bank, slot });
    }
    return m.factory_confirm_slot({ name, bank, slot, current });
  }

  $effect(() => {
    if (!confirming) {
      return;
    }
    const onKeydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.preventDefault();
        void cancelConfirm();
      }
    };
    window.addEventListener("keydown", onKeydown);
    return () => window.removeEventListener("keydown", onKeydown);
  });
</script>

<section class="panel">
  <div class="title-row">
    <div>
      <h2>{m.factory_title()}</h2>
      {#if store.factoryDevice}
        <p class="muted">
          {m.factory_captured_from({
            model: store.factoryDevice.model,
            firmware: store.factoryDevice.firmware,
          })}
        </p>
      {/if}
    </div>
    <button
      onclick={(event) => openConfirm({ kind: "all" }, event)}
      disabled={restoreDisabled}
    >
      {m.factory_restore_all()}
    </button>
  </div>

  {#if !store.factoryLoaded && !store.factoryLoadError}
    <p class="muted">{m.factory_loading()}</p>
  {/if}

  {#if store.factoryLoadError}
    <p class="reason">{m.factory_load_failed()}</p>
    <button
      disabled={store.busy || store.factoryRestoring !== null}
      onclick={retryLoad}
    >
      {m.factory_retry()}
    </button>
  {/if}

  {#if blockReason && !store.factoryRestoring && !store.factoryLoadError && !store.factoryOutcome}
    <p class="reason">{reasonText(blockReason)}</p>
  {/if}

  {#if store.factoryRestoring}
    {@const progress = store.factoryRestoring}
    <div
      class="status"
      role="status"
      aria-live="polite"
      tabindex="-1"
      bind:this={statusNode}
    >
      <span>
        {m.factory_restoring({
          current: String(progress.current),
          total: String(progress.total),
          name: progress.name,
          slot: progress.slot,
        })}
      </span>
      {#if progress.scope !== "slot"}
        <button
          disabled={store.factoryRestoreCancelling}
          onclick={() => store.cancelFactoryRestore()}
        >
          {store.factoryRestoreCancelling ? m.factory_cancelling() : m.factory_cancel()}
        </button>
      {/if}
    </div>
  {:else if store.factoryOutcome}
    {@const outcome = store.factoryOutcome}
    <p
      class="notice"
      role="status"
      aria-live="polite"
      tabindex="-1"
      bind:this={statusNode}
    >
      {outcome.kind === "wrote"
        ? m.factory_wrote({
            written: String(outcome.written),
            total: String(outcome.total),
          })
        : m.factory_cancelled({
            written: String(outcome.written),
            total: String(outcome.total),
          })}
    </p>
  {:else if store.factoryFailedSlot || (store.factoryErrorActive && store.factoryErrorText)}
    <p
      class="reason"
      role="status"
      aria-live="polite"
      tabindex="-1"
      bind:this={statusNode}
    >
      {#if store.factoryFailedSlot}
        {m.factory_failed_at({ slot: store.factoryFailedSlot })}
      {/if}
      {store.factoryErrorText}
    </p>
  {/if}

  {#if store.factoryPresets.length > 0}
    {#each bankIndexes as bank (bank)}
      <section class="bank">
        <div class="bank-head">
          <h3>{m.preset_bank()} {bank + 1}</h3>
          <button
            aria-label={m.factory_restore_bank_aria({ bank: String(bank + 1) })}
            disabled={restoreDisabled}
            onclick={(event) => openConfirm({ kind: "bank", bank }, event)}
          >
            {m.factory_restore_bank()}
          </button>
        </div>
        <ul class="rows">
          {#each presetIndexes as preset (preset)}
            {@const entry = presetAt(bank, preset)}
            <li class="row">
              <span class="slot">{bank + 1}:{preset + 1}</span>
              <span class="name">{entry?.name ?? "-"}</span>
              <button
                aria-label={m.factory_restore_slot_aria({
                  name: entry?.name ?? "-",
                  bank: String(bank + 1),
                  slot: String(preset + 1),
                })}
                disabled={restoreDisabled || entry === null}
                onclick={(event) =>
                  entry &&
                  openConfirm(
                    { kind: "slot", bank, preset, name: entry.name },
                    event,
                  )}
              >
                {m.factory_restore()}
              </button>
            </li>
          {/each}
        </ul>
      </section>
    {/each}
  {/if}
</section>

{#if confirming}
  <div class="backdrop" role="presentation">
    <div
      class="modal"
      use:trapFocus
      role="dialog"
      aria-modal="true"
      aria-label={m.factory_confirm_title()}
    >
      <h3>{m.factory_confirm_title()}</h3>
      <p class="muted">{confirmText(confirming)}</p>
      <div class="actions">
        <button onclick={() => void cancelConfirm()}>{m.factory_cancel()}</button>
        <button class="primary" disabled={restoreDisabled} onclick={() => void confirmRestore()}>
          {m.factory_restore()}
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

  .reason {
    margin: 0;
    color: var(--danger);
    font-size: 0.82rem;
  }

  .status {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    font-size: 0.85rem;
  }

  .bank {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }

  .bank-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    padding: 0.45rem 0.7rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .slot {
    color: var(--text-muted);
    font-size: 0.8rem;
    font-variant-numeric: tabular-nums;
  }

  .name {
    flex: 1;
    overflow-wrap: anywhere;
    font-weight: 600;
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
</style>
