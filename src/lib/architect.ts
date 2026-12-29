import type { ArchitectRound } from "./engine.svelte";

export type DeltaTone = "pos" | "neg" | "dim";

export function deltaTone(delta: number): DeltaTone {
  if (delta > 0.5) return "pos";
  if (delta < -0.5) return "neg";
  return "dim";
}

export function formatArchitectDelta(base: number, delta: number, fmt: (n: number) => string): string {
  if (Math.abs(delta) < 0.5) return "0";
  const sign = delta > 0 ? "+" : "";
  if (Math.abs(base) >= 1) {
    const pct = ((delta / base) * 100).toFixed(1);
    return `${sign}${fmt(delta)} (${sign}${pct}%)`;
  }
  return `${sign}${fmt(delta)}`;
}

export function clampResistTarget(value: number | null | undefined, fallback: number): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return fallback;
  return Math.max(-60, Math.min(90, Math.round(value)));
}

/** Compact JSON payload sent to the Chat assistant when clicking "Explain with AI". */
export function buildArchitectAiPayload(round: ArchitectRound) {
  return {
    round: round.round,
    baseline: {
      dps: Math.round(round.baseline.combinedDps),
      ehp: Math.round(round.baseline.totalEhp),
      maxHitPhys: Math.round(round.baseline.maxHitPhys),
      evasion: Math.round(round.baseline.evasion),
      energyShield: Math.round(round.baseline.energyShield),
      life: Math.round(round.baseline.life),
    },
    branches: round.branches.map((b) => ({
      id: b.id,
      label: b.label,
      summary: b.summary,
      delta: {
        dps: Math.round(b.delta.combinedDps),
        ehp: Math.round(b.delta.totalEhp),
        maxHitPhys: Math.round(b.delta.maxHitPhys),
        evasion: Math.round(b.delta.evasion),
        energyShield: Math.round(b.delta.energyShield),
        life: Math.round(b.delta.life),
      },
      swapPointsFreed: b.swapPointsFreed,
      anoint: b.anointRecommendation,
      flasks: b.flaskChanges,
      supports: b.supportChanges,
      warnings: b.warnings,
    })),
  };
}
