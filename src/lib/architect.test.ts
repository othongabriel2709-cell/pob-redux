import assert from "node:assert/strict";
import { test } from "node:test";
import type { ArchitectBranch, ArchitectMetrics, ArchitectRound } from "./engine.svelte";
import { buildArchitectAiPayload, clampResistTarget, deltaTone, formatArchitectDelta } from "./architect.ts";

const metrics: ArchitectMetrics = {
  combinedDps: 10000,
  totalEhp: 20000,
  maxHitPhys: 5000,
  evasion: 8000,
  energyShield: 0,
  armour: 100,
  life: 2500,
  mana: 600,
  spirit: 100,
  moveSpeed: 1.2,
  fireResist: 75,
  coldResist: 75,
  lightningResist: 75,
  chaosResist: 10,
  strVal: 80,
  dexVal: 180,
  intVal: 70,
  attrDeficitStr: 0,
  attrDeficitDex: 0,
  attrDeficitInt: 0,
};

const branch: ArchitectBranch = {
  id: "dps",
  label: "Max Damage",
  summary: "DPS +15.0% | EHP -5.0% | MaxHit -2.0%",
  stat: "CombinedDPS",
  xml: "<PathOfBuilding2 />",
  finalNodes: [{ id: 123, weaponSet: 0 }],
  metrics: { ...metrics, combinedDps: 11500.4, totalEhp: 19000.2 },
  delta: {
    combinedDps: 1500.4,
    totalEhp: -999.8,
    maxHitPhys: -100,
    evasion: -500,
    energyShield: 0,
    life: 0,
    mana: 0,
    moveSpeed: 0,
  },
  refundCount: 4,
  pointsUsed: 50,
  swapPointsFreed: 2,
  anointRecommendation: "Deadly Draw (+450 DPS)",
  flaskChanges: ["Flask 1: Ultimate Life Flask"],
  supportChanges: ["Elemental Focus -> Cold Penetration"],
  warnings: ["Evasion dropped 32%"],
  score: 6.2,
};

test("deltaTone classifies positive, negative, and near-zero deltas", () => {
  assert.equal(deltaTone(1), "pos");
  assert.equal(deltaTone(0.51), "pos");
  assert.equal(deltaTone(0.2), "dim");
  assert.equal(deltaTone(-0.4), "dim");
  assert.equal(deltaTone(-0.6), "neg");
});

test("formatArchitectDelta handles zero, relative percentages, and zero baseline", () => {
  const fmt = (n: number) => String(Math.round(n));
  assert.equal(formatArchitectDelta(1000, 0.2, fmt), "0");
  assert.equal(formatArchitectDelta(1000, 250, fmt), "+250 (+25.0%)");
  assert.equal(formatArchitectDelta(1000, -100, fmt), "-100 (-10.0%)");
  assert.equal(formatArchitectDelta(0, 42, fmt), "+42");
});

test("buildArchitectAiPayload strips raw XML and finalNodes and rounds metrics cleanly", () => {
  const round: ArchitectRound = { round: 1, baseline: metrics, branches: [branch], ms: 1234 };
  const payload = buildArchitectAiPayload(round);
  assert.equal(payload.round, 1);
  assert.equal(payload.baseline.dps, 10000);
  assert.equal(payload.branches[0].id, "dps");
  assert.equal(payload.branches[0].delta.dps, 1500);
  assert.equal(payload.branches[0].delta.ehp, -1000);
  assert.equal(payload.branches[0].anoint, "Deadly Draw (+450 DPS)");
  assert.deepEqual(payload.branches[0].flasks, ["Flask 1: Ultimate Life Flask"]);
  assert.deepEqual(payload.branches[0].supports, ["Elemental Focus -> Cold Penetration"]);
  assert.deepEqual(payload.branches[0].warnings, ["Evasion dropped 32%"]);
  assert.equal("xml" in payload.branches[0], false);
  assert.equal("finalNodes" in payload.branches[0], false);
});

test("clampResistTarget handles defaults, rounding, NaN, and bounds", () => {
  assert.equal(clampResistTarget(75, 75), 75);
  assert.equal(clampResistTarget(30.4, 0), 30);
  assert.equal(clampResistTarget(-120, 0), -60);
  assert.equal(clampResistTarget(150, 75), 90);
  assert.equal(clampResistTarget(Number.NaN, 0), 0);
  assert.equal(clampResistTarget(null, 75), 75);
  assert.equal(clampResistTarget(undefined, 0), 0);
});
