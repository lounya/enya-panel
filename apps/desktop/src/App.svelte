<script lang="ts">
  import {
    Cable,
    Gauge,
    Languages,
    Music,
    ScanLine,
    SlidersHorizontal,
    Wifi,
    WifiOff,
  } from "lucide-svelte";
  import { onMount } from "svelte";
  import type { DeviceSelector } from "./lib/api/DeviceSelector";
  import type { DeviceState } from "./lib/api/DeviceState";
  import type { DeviceSummary } from "./lib/api/DeviceSummary";
  import * as daemon from "./lib/daemon";
  import { m } from "./lib/paraglide/messages.js";
  import { getLocale, setLocale } from "./lib/paraglide/runtime.js";

  type Screen = "connect" | "device" | "mixer" | "presets";

  let screen = $state<Screen>("connect");
  let locale = $state(getLocale());
  let online = $state(false);
  let device = $state<DeviceSummary | null>(null);
  let deviceState = $state<DeviceState | null>(null);
  let devices = $state<DeviceSummary[]>([]);
  let error = $state<string | null>(null);
  let busy = $state(false);

  const battery = $derived(deviceState?.global?.battery ?? null);
  const activeState = $derived(deviceState?.active_state ?? null);

  async function refresh() {
    try {
      const status = await daemon.daemonStatus();
      if (status.type === "status") {
        online = true;
        device = status.data.device;
        if (status.data.connected) {
          const snapshot = await daemon.state();
          if (snapshot.type === "state") {
            deviceState = snapshot.data.state;
          }
        } else {
          deviceState = null;
        }
      } else if (status.type === "error") {
        online = false;
        error = status.data.message;
      }
    } catch (failure) {
      online = false;
      error = String(failure);
    }
  }

  async function scan() {
    busy = true;
    error = null;
    try {
      const response = await daemon.scan(5000);
      if (response.type === "devices") {
        devices = response.data.devices;
      } else if (response.type === "error") {
        error = response.data.message;
      }
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }

  async function connectTo(selector: DeviceSelector) {
    busy = true;
    error = null;
    try {
      const response = await daemon.connect(selector);
      if (response.type === "connected") {
        device = response.data.device;
        await refresh();
        screen = "device";
      } else if (response.type === "error") {
        error = response.data.message;
      }
    } catch (failure) {
      error = String(failure);
    } finally {
      busy = false;
    }
  }

  function toggleLocale() {
    setLocale(locale === "en" ? "ru" : "en");
  }

  onMount(() => {
    void refresh();
  });
</script>

<div class="app">
  <header class="topbar">
    <div class="brand">
      <Music size={18} />
      <h1>{m.app_title()}</h1>
    </div>
    <div class="readouts">
      <span class="chip">
        {#if online}
          <Wifi size={15} />
        {:else}
          <WifiOff size={15} />
        {/if}
        {online ? m.app_online() : m.app_offline()}
      </span>
      <span class="chip">
        <Gauge size={15} />
        {device?.name ?? m.device_unknown()}
      </span>
      <span class="chip">
        {m.app_battery()}: {battery ?? "-"}/4
      </span>
      <span class="chip">
        {m.app_active_state()}: {activeState ?? "-"}
      </span>
      <button class="language" onclick={toggleLocale} title={m.app_language()}>
        <Languages size={15} />
        {locale === "en" ? "RU" : "EN"}
      </button>
    </div>
  </header>

  <div class="body">
    <nav class="sidebar" aria-label={m.app_title()}>
      <button class:active={screen === "connect"} onclick={() => (screen = "connect")}>
        <Cable size={16} />
        {m.nav_connect()}
      </button>
      <button class:active={screen === "device"} onclick={() => (screen = "device")}>
        <Gauge size={16} />
        {m.nav_device()}
      </button>
      <button class:active={screen === "mixer"} onclick={() => (screen = "mixer")}>
        <SlidersHorizontal size={16} />
        {m.nav_mixer()}
      </button>
      <button class:active={screen === "presets"} onclick={() => (screen = "presets")}>
        <Music size={16} />
        {m.nav_presets()}
      </button>
    </nav>

    <main>
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}

      {#if screen === "connect"}
        <section class="panel">
          <h2>{m.connect_title()}</h2>
          <p class="muted">{m.connect_hint()}</p>
          <div class="row">
            <button onclick={scan} disabled={busy}>
              <ScanLine size={16} />
              {busy ? m.connect_scanning() : m.connect_scan()}
            </button>
          </div>
          {#if devices.length === 0}
            <p class="muted">{m.connect_no_devices()}</p>
          {:else}
            <ul class="devices">
              {#each devices as candidate (candidate.id)}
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
                      onclick={() =>
                        connectTo({ type: "id", data: { id: candidate.id } })}
                      disabled={busy || !candidate.supported}
                    >
                      {m.connect_button()}
                    </button>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </section>
      {:else if screen === "device"}
        <section class="panel">
          <h2>{m.device_title()}</h2>
        </section>
      {:else if screen === "mixer"}
        <section class="panel">
          <h2>{m.mixer_title()}</h2>
        </section>
      {:else}
        <section class="panel">
          <h2>{m.preset_title()}</h2>
        </section>
      {/if}
    </main>
  </div>
</div>

<style>
  .app {
    display: flex;
    flex-direction: column;
    min-height: 100vh;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
    padding: 0.75rem 1.25rem;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  h1 {
    margin: 0;
    font-size: 1.05rem;
    font-weight: 600;
    letter-spacing: 0.01em;
  }

  .readouts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    padding: 0.2rem 0.55rem;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: var(--surface-muted);
    font-size: 0.82rem;
  }

  .language {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.82rem;
  }

  .body {
    display: grid;
    grid-template-columns: 190px 1fr;
    flex: 1;
    min-height: 0;
  }

  .sidebar {
    display: flex;
    flex-direction: column;
    gap: 0.35rem;
    padding: 1rem;
    border-right: 1px solid var(--border);
    background: var(--surface-muted);
  }

  .sidebar button {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    border-color: transparent;
    background: transparent;
    text-align: left;
  }

  .sidebar button.active {
    border-color: var(--border);
    background: var(--surface);
  }

  main {
    padding: 1.25rem;
    overflow: auto;
  }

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

  .error {
    margin: 0 0 1rem;
    padding: 0.6rem 0.85rem;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    color: var(--danger);
  }
</style>
