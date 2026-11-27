<script lang="ts">
  import { onMount } from "svelte";
  import Control from "../components/Control.svelte";
  import { groupChildren } from "../lib/availability";
  import { m } from "../lib/paraglide/messages.js";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const controls = $derived(groupChildren(store.capabilities, "mixer"));

  onMount(() => {
    void store.refreshState();
  });
</script>

<section class="panel">
  <h2>{m.mixer_title()}</h2>

  {#if controls.length === 0}
    <p class="muted">{m.device_missing_paths()}</p>
  {:else}
    {#each controls as view (view.capability.id)}
      <Control {view} {store} />
    {/each}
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
</style>
