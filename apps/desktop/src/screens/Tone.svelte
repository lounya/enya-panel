<script lang="ts">
  import { onMount } from "svelte";
  import Control from "../components/Control.svelte";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { capabilityAvailability, groupChildren } from "../lib/availability";
  import { labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";

  let { store }: { store: PanelStore } = $props();

  const eqChannels = ["tone.eq.guitar", "tone.eq.voice", "tone.eq.bluetooth", "tone.eq.clone"];
  let activeEq = $state(eqChannels[0]);

  const curveWidth = 320;
  const curveHeight = 96;
  const curvePad = 10;

  // FX value slots per type; switch and type always stay visible
  const fxFields: Record<number, string[]> = {
    0: ["pre_delay", "level", "rate", "depth"],
    1: ["rate", "depth"],
    2: ["rate", "depth"],
    3: ["range", "rate", "depth", "mix"],
  };

  const eqViews = $derived(
    eqChannels
      .map((id) => store.capabilities.find((view) => view.capability.id === id))
      .filter((view): view is CapabilityView => view !== undefined),
  );
  const eqControls = $derived(groupChildren(store.capabilities, activeEq));
  const effectCards = $derived(groupChildren(store.capabilities, "tone.effects"));
  const effectsLabel = $derived(
    labelFor(
      store.capabilities.find((view) => view.capability.id === "tone.effects")?.capability.label_key ??
        "capability.tone.effects",
    ),
  );

  const bank = $derived(store.state?.tone_set?.bank ?? null);
  const preset = $derived(readPreset());
  const presetName = $derived(readPresetName());
  const fxType = $derived(readNumber("tone.fx.type"));
  const curve = $derived(buildCurve());

  onMount(() => {
    void store.refreshTone();
    void store.refreshPresets();
    void store.refreshState();
  });

  function label(view: CapabilityView): string {
    return labelFor(view.capability.label_key);
  }

  function selectEq(id: string): void {
    activeEq = id;
    // Clone EQ is a separate read; fetch it while the clone state is missing.
    if (id === "tone.eq.clone" && !store.state?.clone_eq) {
      void store.refreshCloneEq();
    }
  }

  function readNumber(path: string): number | null {
    const value = getPath(store.state, path);
    return typeof value === "number" ? value : null;
  }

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

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const value = path ? getPath(store.state, path) : undefined;
    return value === undefined || value === null ? "-" : String(value);
  }

  function availability(view: CapabilityView) {
    return capabilityAvailability(view, store.hardwareVerified, store.state, store.missing);
  }

  function isControl(view: CapabilityView): boolean {
    const kind = view.capability.kind.kind;
    return kind === "slider" || kind === "toggle" || kind === "enum";
  }

  function bandIndex(view: CapabilityView): number {
    const match = /\.band(\d+)$/.exec(view.capability.id);
    return match ? Number(match[1]) : 0;
  }

  function buildCurve(): { points: string; dots: Array<{ x: number; y: number }> } | null {
    const bands = eqControls
      .filter((view) => /\.band\d+$/.test(view.capability.id))
      .sort((left, right) => bandIndex(left) - bandIndex(right));
    if (bands.length < 2) {
      return null;
    }
    const values: number[] = [];
    for (const band of bands) {
      const path = band.required_state_paths[0];
      const value = path ? getPath(store.state, path) : undefined;
      if (typeof value !== "number") {
        return null;
      }
      values.push(value);
    }
    const first = bands[0].capability.kind;
    const min = first.kind === "slider" ? first.min : 0;
    const max = first.kind === "slider" ? first.max : 24;
    const span = max - min || 1;
    const width = curveWidth - curvePad * 2;
    const height = curveHeight - curvePad * 2;
    const dots = values.map((value, index) => ({
      x: curvePad + (width * index) / (values.length - 1),
      y: curveHeight - curvePad - ((value - min) / span) * height,
    }));
    return {
      dots,
      points: dots.map((dot) => `${dot.x.toFixed(1)},${dot.y.toFixed(1)}`).join(" "),
    };
  }

  function cardControls(card: CapabilityView): CapabilityView[] {
    const children = groupChildren(store.capabilities, card.capability.id);
    if (card.capability.id !== "tone.effects.fx") {
      return children;
    }
    const allowed = fxType === null ? null : (fxFields[fxType] ?? null);
    return children.filter((child) => {
      const id = child.capability.id;
      if (id === "tone.effects.fx.switch" || id === "tone.effects.fx.type") {
        return true;
      }
      if (allowed === null) {
        return false;
      }
      return allowed.includes(id.slice("tone.effects.fx.".length));
    });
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

  {#if eqViews.length === 0}
    <p class="muted">{m.tone_missing()}</p>
  {:else}
    <div class="tabs" role="tablist">
      {#each eqViews as view (view.capability.id)}
        <button
          role="tab"
          aria-selected={activeEq === view.capability.id}
          class:active={activeEq === view.capability.id}
          onclick={() => selectEq(view.capability.id)}
        >
          {label(view)}
        </button>
      {/each}
    </div>

    <div class="eq" role="tabpanel">
      {#if curve}
        <svg
          class="curve"
          viewBox={`0 0 ${curveWidth} ${curveHeight}`}
          role="img"
          aria-label={m.tone_eq_curve()}
        >
          <line
            class="axis"
            x1={curvePad}
            y1={curveHeight - curvePad}
            x2={curveWidth - curvePad}
            y2={curveHeight - curvePad}
          />
          <polyline class="line" points={curve.points} />
          {#each curve.dots as dot, index (index)}
            <circle class="dot" cx={dot.x} cy={dot.y} r="2.5" />
          {/each}
        </svg>
      {/if}

      <div class="controls">
        {#each eqControls as view (view.capability.id)}
          {#if isControl(view)}
            <Control {view} {store} />
          {:else}
            {@const status = availability(view)}
            <div
              class="readout"
              class:unavailable={!status.available}
              title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
            >
              <span class="name">{label(view)}</span>
              <span class="value">{display(view)}</span>
            </div>
          {/if}
        {:else}
          <p class="muted">{m.tone_missing()}</p>
        {/each}
      </div>
    </div>
  {/if}

  <h3>{effectsLabel}</h3>
  <div class="cards">
    {#each effectCards as card (card.capability.id)}
      <section class="card">
        <h4>{label(card)}</h4>
        <div class="controls">
          {#each cardControls(card) as view (view.capability.id)}
            {#if isControl(view)}
              <Control {view} {store} />
            {:else}
              {@const status = availability(view)}
              <div
                class="readout"
                class:unavailable={!status.available}
                title={status.reason ? labelFor(`reason.${status.reason}`) : undefined}
              >
                <span class="name">{label(view)}</span>
                <span class="value">{display(view)}</span>
              </div>
            {/if}
          {/each}
        </div>
      </section>
    {:else}
      <p class="muted">{m.tone_missing()}</p>
    {/each}
  </div>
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

  h3 {
    margin: 0.5rem 0 0;
    font-size: 1rem;
    font-weight: 600;
  }

  h4 {
    margin: 0 0 0.5rem;
    font-size: 0.95rem;
    font-weight: 600;
  }

  .muted {
    margin: 0;
    color: var(--text-muted);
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

  .tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .tabs button {
    border-color: transparent;
    background: var(--surface-muted);
  }

  .tabs button.active {
    border-color: var(--border);
    background: var(--surface);
    font-weight: 600;
  }

  .eq {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }

  .curve {
    width: 100%;
    max-width: 640px;
    height: auto;
    padding: 0.4rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .axis {
    stroke: var(--border);
    stroke-width: 1;
  }

  .line {
    fill: none;
    stroke: var(--accent);
    stroke-width: 2;
    stroke-linejoin: round;
  }

  .dot {
    fill: var(--accent);
  }

  .controls {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 0.5rem;
  }

  .readout {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 0.5rem;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .readout.unavailable {
    opacity: 0.6;
  }

  .name {
    color: var(--text-muted);
    font-size: 0.82rem;
  }

  .value {
    font-variant-numeric: tabular-nums;
    font-weight: 600;
  }

  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(300px, 1fr));
    gap: 0.75rem;
  }

  .card {
    padding: 0.75rem 0.85rem;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--surface-muted);
  }
</style>
