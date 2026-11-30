<script lang="ts">
  import { Cable, Gauge, Languages, Music, Settings as SettingsIcon, SlidersHorizontal, Waves, Wifi, WifiOff, Wrench } from "lucide-svelte";
  import { onMount } from "svelte";
  import LibraryEditor from "./components/LibraryEditor.svelte";
  import { m } from "./lib/paraglide/messages.js";
  import { getPath } from "./lib/state_paths";
  import { PanelStore } from "./lib/store.svelte";
  import Connect from "./screens/Connect.svelte";
  import Device from "./screens/Device.svelte";
  import Mixer from "./screens/Mixer.svelte";
  import Presets from "./screens/Presets.svelte";
  import Settings from "./screens/Settings.svelte";
  import Tone from "./screens/Tone.svelte";
  import Tools from "./screens/Tools.svelte";

  type Screen = "connect" | "device" | "tone" | "tools" | "mixer" | "presets" | "settings";

  const store = new PanelStore();
  let screen = $state<Screen>("connect");

  const battery = $derived(getPath(store.state, "global.battery"));
  const activeState = $derived(store.state?.active_state ?? null);
  const hasTools = $derived(
    store.capabilities.some(
      (view) => view.capability.id === "tools" || view.capability.id.startsWith("tools."),
    ),
  );

  $effect(() => {
    if (screen === "tools" && !hasTools) {
      screen = "device";
    }
  });

  onMount(() => {
    let active = true;
    void store.refreshStatus().then(() => {
      if (!active) {
        return;
      }
      if (store.connected) {
        screen = "device";
      }
      store.startStatusPolling();
    });
    return () => {
      active = false;
      store.stopStatusPolling();
    };
  });

  function batteryLabel(): string {
    return typeof battery === "number" ? `${battery}/4` : "-";
  }
</script>

{#key store.locale}
  <div class="app">
    <div
      class="shell"
      inert={store.libraryEditor !== null || store.libraryEditorError !== null || store.libraryEditorLoading}
      aria-hidden={store.libraryEditor !== null || store.libraryEditorError !== null || store.libraryEditorLoading ? "true" : undefined}
    >
      <header class="topbar">
        <div class="brand">
          <Music size={18} />
          <h1>{m.app_title()}</h1>
        </div>
        <div class="readouts">
          <span class="chip">
            {#if store.connection === "offline"}
              <WifiOff size={15} />
              {m.app_offline()}
            {:else}
              <Wifi size={15} />
              {store.connection === "connected" ? m.device_connected() : m.app_online()}
            {/if}
          </span>
          <span class="chip">
            <Gauge size={15} />
            {store.device?.name ?? m.device_unknown()}
          </span>
          <span class="chip">
            {m.app_battery()}: {batteryLabel()}
          </span>
          <span class="chip">
            {m.app_active_state()}: {activeState ?? "-"}
          </span>
          <button class="language" onclick={() => store.toggleLocale()} title={m.app_language()}>
            <Languages size={15} />
            {store.locale === "en" ? "RU" : "EN"}
          </button>
        </div>
      </header>

      <div class="body">
        <nav class="sidebar" aria-label={m.app_title()}>
          <button class:active={screen === "connect"} onclick={() => (screen = "connect")}>
            <Cable size={16} />
            {m.nav_connect()}
          </button>
          <button
            class:active={screen === "device"}
            disabled={!store.connected}
            onclick={() => (screen = "device")}
          >
            <Gauge size={16} />
            {m.nav_device()}
          </button>
          <!-- The library is local, so Presets stays reachable without a guitar. -->
          <button
            class:active={screen === "presets"}
            onclick={() => (screen = "presets")}
          >
            <Music size={16} />
            {m.nav_presets()}
          </button>
          <button
            class:active={screen === "tone"}
            disabled={!store.connected}
            onclick={() => (screen = "tone")}
          >
            <Waves size={16} />
            {m.nav_tone()}
          </button>
          <button
            class:active={screen === "mixer"}
            disabled={!store.connected}
            onclick={() => (screen = "mixer")}
          >
            <SlidersHorizontal size={16} />
            {m.nav_mixer()}
          </button>
          {#if hasTools}
            <button
              class:active={screen === "tools"}
              disabled={!store.connected}
              onclick={() => (screen = "tools")}
            >
              <Wrench size={16} />
              {m.nav_tools()}
            </button>
          {/if}
          <button
            class:active={screen === "settings"}
            disabled={!store.connected}
            onclick={() => (screen = "settings")}
          >
            <SettingsIcon size={16} />
            {m.nav_settings()}
          </button>
        </nav>

        <main>
          {#if store.errorText}
            <p class="error" role="alert">{store.errorText}</p>
          {/if}

          {#if screen === "connect"}
            <Connect {store} onconnected={() => (screen = "device")} />
          {:else if screen === "device"}
            <Device {store} />
          {:else if screen === "tone"}
            <Tone {store} />
          {:else if screen === "tools"}
            <Tools {store} />
          {:else if screen === "mixer"}
            <Mixer {store} />
          {:else if screen === "presets"}
            <Presets {store} />
          {:else}
            <Settings {store} />
          {/if}
        </main>
      </div>
    </div>
    {#if store.libraryEditor || store.libraryEditorError || store.libraryEditorLoading}
      <LibraryEditor {store} />
    {/if}
  </div>
{/key}

<style>
  .app {
    min-height: 100vh;
  }

  .shell {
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

  .error {
    margin: 0 0 1rem;
    padding: 0.6rem 0.85rem;
    border: 1px solid var(--danger);
    border-radius: var(--radius);
    color: var(--danger);
  }
</style>
