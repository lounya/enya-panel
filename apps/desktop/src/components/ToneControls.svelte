<script lang="ts">
  import type { CapabilityValue } from "../lib/api/CapabilityValue";
  import type { CapabilityView } from "../lib/api/CapabilityView";
  import { groupChildren, type AvailabilityResult } from "../lib/availability";
  import { invalidToneReason, labelFor } from "../lib/i18n";
  import { m } from "../lib/paraglide/messages.js";
  import { getPath } from "../lib/state_paths";
  import type { PanelStore } from "../lib/store.svelte";
  import { fxFieldVisible, fxParamApplicable, type InvalidToneField } from "../lib/tone_draft";
  import Control from "./Control.svelte";

  let {
    capabilities,
    state: stateValue,
    busy,
    disabled,
    onSet = null,
    store = null,
    showCloneEq = true,
    showVoiceReverb = false,
    showAllFxFields = false,
    showReset = true,
    showWarnings = false,
    invalidFields = [],
  }: {
    capabilities: CapabilityView[];
    state: unknown;
    busy: boolean;
    disabled: (view: CapabilityView) => AvailabilityResult;
    onSet?:
      | ((view: CapabilityView, value: CapabilityValue) => Promise<boolean> | boolean | null)
      | null;
    store?: PanelStore | null;
    showCloneEq?: boolean;
    showVoiceReverb?: boolean;
    showAllFxFields?: boolean;
    showReset?: boolean;
    showWarnings?: boolean;
    invalidFields?: InvalidToneField[];
  } = $props();

  const allEqChannels = [
    "tone.eq.guitar",
    "tone.eq.voice",
    "tone.eq.bluetooth",
    "tone.eq.clone",
  ];
  const eqChannels = $derived(
    showCloneEq ? allEqChannels : allEqChannels.filter((id) => id !== "tone.eq.clone"),
  );
  let activeEq = $state("tone.eq.guitar");

  const curveWidth = 320;
  const curveHeight = 96;
  const curvePad = 10;

  const eqViews = $derived(
    eqChannels
      .map((id) => capabilities.find((view) => view.capability.id === id))
      .filter((view): view is CapabilityView => view !== undefined),
  );
  const eqControls = $derived(groupChildren(capabilities, activeEq));
  const effectCards = $derived(groupChildren(capabilities, "tone.effects"));
  const effectsLabel = $derived(
    labelFor(
      capabilities.find((view) => view.capability.id === "tone.effects")?.capability
        .label_key ?? "capability.tone.effects",
    ),
  );
  const voiceReverbCard = $derived(
    capabilities.find((view) => view.capability.id === "tone.eq.voice_reverb") ?? null,
  );
  const fxType = $derived(readNumber("tone.fx.type"));
  const curve = $derived(buildCurve());

  $effect(() => {
    if (!eqChannels.includes(activeEq)) {
      activeEq = eqChannels[0] ?? "tone.eq.guitar";
    }
  });

  function label(view: CapabilityView): string {
    return labelFor(view.capability.label_key);
  }

  function selectEq(id: string): void {
    activeEq = id;
    if (id === "tone.eq.clone" && store && !store.state?.clone_eq) {
      void store.refreshCloneEq();
    }
  }

  function readNumber(path: string): number | null {
    const value = getPath(stateValue, path);
    return typeof value === "number" ? value : null;
  }

  function display(view: CapabilityView): string {
    const path = view.required_state_paths[0];
    const value = path ? getPath(stateValue, path) : undefined;
    return value === undefined || value === null ? "-" : String(value);
  }

  function availability(view: CapabilityView): AvailabilityResult {
    return disabled(view);
  }

  function isControl(view: CapabilityView): boolean {
    if (view.capability.read_only) {
      return false;
    }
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
      const value = path ? getPath(stateValue, path) : undefined;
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
    const children = groupChildren(capabilities, card.capability.id);
    if (card.capability.id !== "tone.effects.fx") {
      return children;
    }
    return children.filter((child) => {
      const id = child.capability.id;
      if (!id.startsWith("tone.effects.fx.")) {
        return true;
      }
      if (showAllFxFields) {
        return true;
      }
      return fxFieldVisible(fxType, id.slice("tone.effects.fx.".length));
    });
  }

  function renderedViews(): CapabilityView[] {
    const views = [...eqControls];
    for (const card of effectCards) {
      views.push(...cardControls(card));
    }
    if (showVoiceReverb && voiceReverbCard) {
      views.push(...cardControls(voiceReverbCard));
    }
    return views;
  }

  const warningCount = $derived(renderedViews().filter((view) => warning(view) !== null).length);

  function warning(view: CapabilityView): string | null {
    if (!showWarnings || view.capability.read_only) {
      return null;
    }
    const id = view.capability.id;
    if (
      id.startsWith("tone.effects.fx.") &&
      !fxParamApplicable(fxType, id.slice("tone.effects.fx.".length))
    ) {
      return null;
    }
    const action = view.actions.set;
    if (!action || action.command === null) {
      return m.library_editor_command_missing();
    }
    if (!action.effect_verified) {
      return m.library_editor_effect_unverified();
    }
    return null;
  }

  function invalid(view: CapabilityView): string | null {
    const entry = invalidFields.find((field) => field.capabilityId === view.capability.id);
    if (!entry) {
      return null;
    }
    return invalidToneReason(entry.reason);
  }
</script>

<section class="panel">
  {#if showWarnings && warningCount > 0}
    <p class="warning-badge">
      {m.library_editor_push_warning({ count: String(warningCount) })}
    </p>
  {/if}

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
            <Control
              {view}
              {store}
              state={stateValue}
              {busy}
              {onSet}
              showReset={showReset}
              disabled={availability(view)}
              warning={warning(view) ?? invalid(view)}
            />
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
              <Control
                {view}
                {store}
                state={stateValue}
                {busy}
                {onSet}
                showReset={showReset}
                disabled={availability(view)}
                warning={warning(view) ?? invalid(view)}
              />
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

    {#if showVoiceReverb && voiceReverbCard}
      <div class="card">
        <h3>{label(voiceReverbCard)}</h3>
        {#each cardControls(voiceReverbCard) as view (view.capability.id)}
          {#if isControl(view)}
            <Control
              {view}
              {store}
              state={stateValue}
              {busy}
              {onSet}
              showReset={showReset}
              disabled={availability(view)}
              warning={warning(view) ?? invalid(view)}
            />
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
    {/if}
  </div>
</section>

<style>
  .panel {
    display: flex;
    flex-direction: column;
    gap: 1rem;
    max-width: 960px;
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

  .warning-badge {
    margin: 0;
    color: var(--warning, #b45309);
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
