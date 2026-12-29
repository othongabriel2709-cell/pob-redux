<script lang="ts">
  import { architectApply, architectRound, type ArchitectBranch, type ArchitectRound } from "$lib/engine.svelte";
  import { buildArchitectAiPayload, clampResistTarget, deltaTone, formatArchitectDelta } from "$lib/architect";
  import { build } from "$lib/state/build.svelte";
  import { chat } from "$lib/state/chat.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { formatNumber } from "$lib/i18n/format";
  import { m } from "$lib/paraglide/messages";
  import Icon from "$lib/components/Icon.svelte";

  let keepKeystones = $state(true);
  let keepJewels = $state(true);
  let minElemResist = $state(75);
  let minChaosResist = $state(0);
  let running = $state(false);
  let applying = $state(false);
  let error = $state<string | null>(null);
  let round1 = $state<ArchitectRound | null>(null);
  let round2 = $state<ArchitectRound | null>(null);
  let chosenR1 = $state<ArchitectBranch | null>(null);

  const activeRound = $derived(round2 ?? round1);
  let lastGen = $state<number | undefined>(undefined);

  // Clear stale branches when the user loads a different build so applying can never overwrite the new build.
  $effect(() => {
    const gen = build.info?.generation;
    if (lastGen !== undefined && gen !== lastGen && !applying) {
      round1 = null;
      round2 = null;
      chosenR1 = null;
      error = null;
    }
    lastGen = gen;
  });

  const fmt = (n: number) => formatNumber(Math.round(n));
  const fmtDelta = (base: number, delta: number) => formatArchitectDelta(base, delta, fmt);
  const deltaClass = deltaTone;

  async function startRound1() {
    if (running || applying || !build.loaded) return;
    running = true;
    error = null;
    round2 = null;
    chosenR1 = null;
    try {
      const r = await architectRound({
        round: 1,
        keepKeystones,
        keepJewels,
        minElemResist: clampResistTarget(minElemResist, 75),
        minChaosResist: clampResistTarget(minChaosResist, 0),
      });
      round1 = r.result;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      running = false;
    }
  }

  async function pickRound1(branch: ArchitectBranch) {
    if (running || applying) return;
    running = true;
    error = null;
    chosenR1 = branch;
    try {
      const r = await architectRound({
        round: 2,
        seedXml: branch.xml,
        minElemResist: clampResistTarget(minElemResist, 75),
        minChaosResist: clampResistTarget(minChaosResist, 0),
      });
      round2 = r.result;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      running = false;
    }
  }

  function backToRound1() {
    if (running || applying) return;
    round2 = null;
    chosenR1 = null;
    error = null;
  }

  async function applyBranch(branch: ArchitectBranch, mode: "new_spec" | "replace") {
    if (running || applying) return;
    applying = true;
    error = null;
    try {
      await build.run(async () => {
        await architectApply({ xml: branch.xml, finalNodes: branch.finalNodes, mode });
      });
      ui.notify(mode === "new_spec" ? m.architect_applied_spec() : m.architect_applied_replace());
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      applying = false;
    }
  }

  function explainWithAi() {
    const r = activeRound;
    if (!r) return;
    const payload = buildArchitectAiPayload(r);
    chat.open = true;
    void chat.send({ text: `${m.architect_ai_prompt()}\n\n\`\`\`json\n${JSON.stringify(payload, null, 2)}\n\`\`\`` });
  }
</script>

<div class="arch">
  <div class="arch-head">
    <div class="steps" aria-label={m.architect_tab()}>
      <span class={["step", { on: !round2 }]}>{m.architect_step_1()}</span>
      <span class="sep" aria-hidden="true">→</span>
      <span class={["step", { on: !!round2 }]}>{m.architect_step_2()}</span>
      {#if activeRound}
        <span class="dim small num">({(activeRound.ms / 1000).toFixed(1)}s)</span>
      {/if}
    </div>
    <div class="controls">
      <label class="toggle">
        <input type="checkbox" bind:checked={keepKeystones} disabled={running || applying} />
        <span>{m.architect_keep_keystones()}</span>
      </label>
      <label class="toggle">
        <input type="checkbox" bind:checked={keepJewels} disabled={running || applying} />
        <span>{m.architect_keep_jewels()}</span>
      </label>
      <label class="num-field">
        <span>{m.architect_min_elem()}</span>
        <input
          type="number"
          min="-60"
          max="90"
          step="5"
          aria-label={m.architect_min_elem()}
          bind:value={minElemResist}
          disabled={running || applying}
        />
      </label>
      <label class="num-field">
        <span>{m.architect_min_chaos()}</span>
        <input
          type="number"
          min="-60"
          max="90"
          step="5"
          aria-label={m.architect_min_chaos()}
          bind:value={minChaosResist}
          disabled={running || applying}
        />
      </label>
      {#if round2}
        <button class="btn sm ghost" disabled={running || applying} onclick={backToRound1}>{m.architect_back()}</button>
        {#if chosenR1}
          <button class="btn sm ghost" disabled={running || applying} onclick={() => chosenR1 && pickRound1(chosenR1)}>{m.architect_rerun_r2()}</button>
        {/if}
      {/if}
      {#if activeRound}
        <button class="btn sm ghost" disabled={running || applying} onclick={explainWithAi}>{m.architect_explain_ai()}</button>
      {/if}
      <button class="btn sm primary" disabled={running || applying || !build.loaded} onclick={startRound1}>
        {running ? m.architect_running() : activeRound ? m.architect_restart() : m.architect_start()}
      </button>
    </div>
  </div>

  {#if error}
    <div class="arch-err" role="alert">{error}</div>
  {/if}

  {#if !activeRound && !running}
    <p class="dim small intro">{m.architect_intro()}</p>
  {:else if running}
    <div class="loading">
      <Icon name="sparkle" size={14} />
      <span>{round2 || chosenR1 ? m.architect_running_r2() : m.architect_running_r1()}</span>
    </div>
  {:else if activeRound}
    <div class="grid">
      {#each activeRound.branches as branch (branch.id)}
        <article class="bcard">
          <header class="bhead">
            <h3>{branch.label}</h3>
            <span class={["score num", { pos: branch.score > 0, neg: branch.score < 0 }]}>{branch.score > 0 ? "+" : ""}{branch.score.toFixed(1)}</span>
          </header>
          <p class="bsum">{branch.summary}</p>
          <dl class="metrics num">
            <div><dt>DPS</dt><dd class={deltaClass(branch.delta.combinedDps)}>{fmt(branch.metrics.combinedDps)} <span class="d">{fmtDelta(activeRound.baseline.combinedDps, branch.delta.combinedDps)}</span></dd></div>
            <div><dt>EHP</dt><dd class={deltaClass(branch.delta.totalEhp)}>{fmt(branch.metrics.totalEhp)} <span class="d">{fmtDelta(activeRound.baseline.totalEhp, branch.delta.totalEhp)}</span></dd></div>
            <div><dt>Max Hit</dt><dd class={deltaClass(branch.delta.maxHitPhys)}>{fmt(branch.metrics.maxHitPhys)} <span class="d">{fmtDelta(activeRound.baseline.maxHitPhys, branch.delta.maxHitPhys)}</span></dd></div>
            <div><dt>Evasion</dt><dd class={deltaClass(branch.delta.evasion)}>{fmt(branch.metrics.evasion)} <span class="d">{fmtDelta(activeRound.baseline.evasion, branch.delta.evasion)}</span></dd></div>
            <div><dt>ES</dt><dd class={deltaClass(branch.delta.energyShield)}>{fmt(branch.metrics.energyShield)} <span class="d">{fmtDelta(activeRound.baseline.energyShield, branch.delta.energyShield)}</span></dd></div>
            <div><dt>Life</dt><dd class={deltaClass(branch.delta.life)}>{fmt(branch.metrics.life)} <span class="d">{fmtDelta(activeRound.baseline.life, branch.delta.life)}</span></dd></div>
            <div><dt>Res</dt><dd>{Math.round(branch.metrics.fireResist)}/{Math.round(branch.metrics.coldResist)}/{Math.round(branch.metrics.lightningResist)}/{Math.round(branch.metrics.chaosResist)}%</dd></div>
          </dl>

          {#if branch.anointRecommendation || branch.flaskChanges.length || branch.supportChanges.length || branch.swapPointsFreed > 0}
            <ul class="changes">
              {#if branch.swapPointsFreed > 0}<li>Swap: +{branch.swapPointsFreed} pts</li>{/if}
              {#if branch.anointRecommendation}<li>Anoint: {branch.anointRecommendation}</li>{/if}
              {#each branch.flaskChanges as fc}<li>{fc}</li>{/each}
              {#each branch.supportChanges as sc}<li>{sc}</li>{/each}
            </ul>
          {/if}

          {#if branch.warnings.length}
            <ul class="warns">
              {#each branch.warnings as w}<li>{w}</li>{/each}
            </ul>
          {/if}

          <footer class="bfoot">
            {#if activeRound.round === 1}
              <button class="btn sm primary" disabled={running || applying} onclick={() => pickRound1(branch)}>{m.architect_pick_branch()}</button>
              <button class="btn sm ghost" disabled={running || applying} onclick={() => applyBranch(branch, "new_spec")}>{m.architect_apply_spec()}</button>
            {:else}
              <button class="btn sm primary" disabled={running || applying} onclick={() => applyBranch(branch, "replace")}>{m.architect_apply_replace()}</button>
              {#if !branch.anointRecommendation && !branch.flaskChanges.length && !branch.supportChanges.length}
                <button class="btn sm ghost" disabled={running || applying} onclick={() => applyBranch(branch, "new_spec")}>{m.architect_apply_spec()}</button>
              {/if}
            {/if}
          </footer>
        </article>
      {/each}
    </div>
  {/if}
</div>

<style>
  .arch { display: flex; flex-direction: column; gap: 12px; padding: 14px; min-height: 0; overflow-y: auto; container-type: inline-size; }
  .arch-head { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; padding-bottom: 10px; border-bottom: 1px solid var(--line-0); }
  .steps { display: flex; align-items: center; gap: 8px; font-size: var(--fs-sm); color: var(--fg-2); }
  .step.on { color: var(--fg-0); font-weight: 600; }
  .sep { color: var(--fg-3); }
  .controls { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; }
  .toggle { display: inline-flex; align-items: center; gap: 5px; font-size: var(--fs-xs); color: var(--fg-2); cursor: pointer; }
  .num-field { display: inline-flex; align-items: center; gap: 4px; font-size: var(--fs-xs); color: var(--fg-2); }
  .num-field input { width: 52px; padding: 2px 5px; border: 1px solid var(--line-1); border-radius: var(--r-2); background: var(--bg-0); color: var(--fg-0); font-size: var(--fs-xs); font-variant-numeric: tabular-nums; }
  .num-field input:disabled { opacity: 0.55; }
  .intro { margin: 0; max-width: 68ch; line-height: 1.5; }
  .loading { display: inline-flex; align-items: center; gap: 8px; padding: 16px; border: 1px solid var(--line-0); border-radius: var(--r-2); background: var(--bg-1); color: var(--fg-1); font-size: var(--fs-sm); }
  .arch-err { padding: 8px 10px; border: 1px solid color-mix(in oklab, var(--bad) 55%, var(--line-1)); border-radius: var(--r-2); color: var(--bad); font-size: var(--fs-xs); }
  .grid { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
  @container (max-width: 720px) { .grid { grid-template-columns: 1fr; } }
  .bcard { display: flex; flex-direction: column; gap: 10px; padding: 12px; border: 1px solid var(--line-1); border-radius: var(--r-2); background: var(--bg-1); }
  .bhead { display: flex; align-items: baseline; justify-content: space-between; gap: 8px; }
  .bhead h3 { margin: 0; font-size: var(--fs-sm); font-weight: 600; color: var(--fg-0); }
  .score { font-size: var(--fs-xs); color: var(--fg-2); }
  .bsum { margin: 0; font-size: var(--fs-xs); color: var(--fg-2); }
  .metrics { display: grid; gap: 4px; margin: 0; font-size: var(--fs-xs); }
  .metrics > div { display: flex; justify-content: space-between; gap: 8px; }
  .metrics dt { color: var(--fg-2); }
  .metrics dd { margin: 0; color: var(--fg-0); text-align: right; }
  .metrics .d { color: var(--fg-2); font-size: var(--fs-2xs); margin-left: 4px; }
  .pos { color: var(--ok) !important; }
  .neg { color: var(--bad) !important; }
  .changes, .warns { margin: 0; padding-left: 16px; font-size: var(--fs-2xs); display: grid; gap: 2px; }
  .changes { color: var(--fg-1); }
  .warns { color: var(--warn); }
  .bfoot { display: flex; flex-wrap: wrap; gap: 6px; margin-top: auto; padding-top: 6px; border-top: 1px solid var(--line-0); }
</style>
