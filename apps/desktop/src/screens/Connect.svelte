<script lang="ts">
  import { ScanLine } from "lucide-svelte";
  import type { DeviceSummary } from "../lib/api/DeviceSummary";
  import { m } from "../lib/paraglide/messages.js";
  import type { PanelStore } from "../lib/store.svelte";

  let { store, onconnected }: { store: PanelStore; onconnected?: () => void } = $props();

  async function scan(): Promise<void> {
    await store.scan();
    if (store.connected) {
      onconnected?.();
    }
  }

  async function connect(candidate: DeviceSummary): Promise<void> {
    if (await store.connectTo({ type: "id", data: { id: candidate.id } })) {
      onconnected?.();
    }
  }
</script>

<section class="panel">
  <h2>{m.connect_title()}</h2>
  <p class="muted">{m.connect_hint()}</p>

  <div class="row">
    <button onclick={scan} disabled={store.scanning || store.busy}>
      <ScanLine size={16} />
      {store.scanning ? m.connect_scanning() : m.connect_scan()}
    </button>
  </div>

  {#if store.devices.length === 0}
    <p class="muted">{m.connect_no_devices()}</p>
  {:else}
    <ul class="devices">
      {#each store.devices as candidate (candidate.id)}
        <li>
          <div class="device-name">
            <strong>{candidate.name ?? candidate.id}</strong>
            <span class="badge">
              {candidate.supported ? m.connect_supported() : m.connect_unsupported()}
            </span>
          </div>
          <div class="row">
            <span class="muted">{m.connect_rssi()}: {candidate.rssi ?? "-"}</span>
            <button
              onclick={() => connect(candidate)}
              disabled={store.busy || !candidate.supported}
            >
              {m.connect_button()}
            </button>
          </div>
        </li>
      {/each}
    </ul>
  {/if}
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 0.85rem;
    max-width: 720px;
  }

  h2 {
    margin: 0;
    font-size: 1.2rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
  }

  .row {
    display: flex;
    align-items: center;
    gap: 0.75rem;
  }

  .devices {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .devices li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.7rem 0.85rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .device-name {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .badge {
    padding: 0.1rem 0.45rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    color: var(--text-muted);
    font-size: 0.75rem;
  }
</style>
