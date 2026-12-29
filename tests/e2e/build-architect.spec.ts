import { mkdirSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENSHOT_DIR = "target/playwright/screenshots";

async function installArchitectMock(page: Page, game: "poe1" | "poe2", failRound1Once = false) {
  await page.addInitScript(
    ({ gameMode, failFirst }) => {
      let failedOnce = false;
      const applied: { mode: string; xml: string }[] = [];
      const roundCalls: Record<string, unknown>[] = [];
      (window as unknown as Record<string, unknown>).__architectApplied = applied;
      (window as unknown as Record<string, unknown>).__architectRoundCalls = roundCalls;

      const baseMetrics = {
        combinedDps: 50000,
        totalEhp: 15000,
        maxHitPhys: 4000,
        evasion: 9000,
        energyShield: 0,
        armour: 200,
        life: 2400,
        mana: 700,
        spirit: 100,
        moveSpeed: 1.25,
        fireResist: 75,
        coldResist: 75,
        lightningResist: 75,
        chaosResist: 10,
        strVal: 90,
        dexVal: 190,
        intVal: 75,
        attrDeficitStr: 0,
        attrDeficitDex: 0,
        attrDeficitInt: 0,
      };

      const round1Payload = {
        round: 1,
        baseline: baseMetrics,
        ms: 1420,
        branches: [
          {
            id: "dps",
            label: "Max Damage",
            summary: "DPS +18.0% | EHP -12.0% | MaxHit -8.0%",
            stat: "CombinedDPS",
            xml: "<PathOfBuilding2><DPS /></PathOfBuilding2>",
            finalNodes: [{ id: 101, weaponSet: 0 }],
            metrics: { ...baseMetrics, combinedDps: 59000, totalEhp: 13200, maxHitPhys: 3680, evasion: 5800 },
            delta: { combinedDps: 9000, totalEhp: -1800, maxHitPhys: -320, evasion: -3200, energyShield: 0, life: -100, mana: 0, moveSpeed: 0 },
            refundCount: 14,
            pointsUsed: 90,
            swapPointsFreed: 4,
            anointRecommendation: null,
            flaskChanges: [],
            supportChanges: [],
            warnings: ["Evasion dropped 36%"],
            score: 4.5,
          },
          {
            id: "identity",
            label: "Identity Balance",
            summary: "DPS +11.0% | EHP +6.0% | MaxHit +5.0%",
            stat: "Identity",
            xml: "<PathOfBuilding2><Identity /></PathOfBuilding2>",
            finalNodes: [{ id: 102, weaponSet: 0 }],
            metrics: { ...baseMetrics, combinedDps: 55500, totalEhp: 15900, maxHitPhys: 4200, evasion: 9800 },
            delta: { combinedDps: 5500, totalEhp: 900, maxHitPhys: 200, evasion: 800, energyShield: 0, life: 120, mana: 0, moveSpeed: 0 },
            refundCount: 9,
            pointsUsed: 90,
            swapPointsFreed: 2,
            anointRecommendation: null,
            flaskChanges: [],
            supportChanges: [],
            warnings: [],
            score: 8.8,
          },
          {
            id: "ehp",
            label: "Survivability",
            summary: "DPS -3.0% | EHP +28.0% | MaxHit +22.0%",
            stat: "TotalEHP",
            xml: "<PathOfBuilding2><EHP /></PathOfBuilding2>",
            finalNodes: [{ id: 103, weaponSet: 0 }],
            metrics: { ...baseMetrics, combinedDps: 48500, totalEhp: 19200, maxHitPhys: 4880, life: 2900 },
            delta: { combinedDps: -1500, totalEhp: 4200, maxHitPhys: 880, evasion: 200, energyShield: 0, life: 500, mana: 0, moveSpeed: 0 },
            refundCount: 16,
            pointsUsed: 90,
            swapPointsFreed: 0,
            anointRecommendation: null,
            flaskChanges: [],
            supportChanges: [],
            warnings: [],
            score: 10.9,
          },
        ],
      };

      const round2Payload = {
        round: 2,
        baseline: round1Payload.branches[1].metrics,
        ms: 980,
        branches: [
          {
            id: "swap_aggressive",
            label: "Aggressive Swap",
            summary: "Freed 6 pts | DPS +7.2% | EHP -3.1%",
            stat: "weapon_swap_tradeoff",
            xml: "<PathOfBuilding2><SwapAgg /></PathOfBuilding2>",
            finalNodes: [{ id: 102, weaponSet: 0 }, { id: 201, weaponSet: 2 }],
            metrics: { ...round1Payload.branches[1].metrics, combinedDps: 59500, totalEhp: 15400 },
            delta: { combinedDps: 4000, totalEhp: -500, maxHitPhys: -100, evasion: -200, energyShield: 0, life: 0, mana: 0, moveSpeed: 0 },
            refundCount: 0,
            pointsUsed: 90,
            swapPointsFreed: 6,
            anointRecommendation: null,
            flaskChanges: [],
            supportChanges: [],
            warnings: [],
            score: 2.5,
          },
          {
            id: "swap_safe_anoint",
            label: "Safe Swap + Anoint",
            summary: "Freed 2 pts | Anoint: Deadly Draw (+2100 DPS)",
            stat: "weapon_swap_safe",
            xml: "<PathOfBuilding2><SwapSafe /></PathOfBuilding2>",
            finalNodes: [{ id: 102, weaponSet: 0 }, { id: 202, weaponSet: 2 }],
            metrics: { ...round1Payload.branches[1].metrics, combinedDps: 56200, totalEhp: 16100 },
            delta: { combinedDps: 700, totalEhp: 200, maxHitPhys: 50, evasion: 100, energyShield: 0, life: 0, mana: 0, moveSpeed: 0 },
            refundCount: 0,
            pointsUsed: 90,
            swapPointsFreed: 2,
            anointRecommendation: "Deadly Draw (+2100 DPS)",
            flaskChanges: [],
            supportChanges: [],
            warnings: [],
            score: 1.3,
          },
          {
            id: "skills_flasks",
            label: "Flasks & Supports",
            summary: "1 flask/charm upgrade(s) | DPS +4.5% | EHP +1.9%",
            stat: "flasks_and_supports",
            xml: "<PathOfBuilding2><SkillsFlasks /></PathOfBuilding2>",
            finalNodes: [{ id: 102, weaponSet: 0 }],
            metrics: { ...round1Payload.branches[1].metrics, combinedDps: 58000, totalEhp: 16200 },
            delta: { combinedDps: 2500, totalEhp: 300, maxHitPhys: 80, evasion: 0, energyShield: 0, life: 0, mana: 0, moveSpeed: 0 },
            refundCount: 0,
            pointsUsed: 90,
            swapPointsFreed: 0,
            anointRecommendation: null,
            flaskChanges: ["Flask 1: Ultimate Life Flask"],
            supportChanges: ["Martial Tempo -> Cold Penetration"],
            warnings: [],
            score: 3.3,
          },
        ],
      };

      let generation = 1;
      const buildInfo = () => ({
        generation,
        checkpointScope: 1,
        name: "Architect E2E Build",
        file: null,
        level: 60,
        levelAuto: false,
        classId: 2,
        className: "Ranger",
        ascendClassId: 1,
        ascendClassName: "Deadeye",
        secondaryAscendClassId: 0,
        secondaryAscendClassName: null,
        mainSocketGroup: 1,
        treeVersion: "0_3",
        unsaved: false,
        bandit: null,
        rev: generation,
      });

      const handleEngine = (method: string) => {
        switch (method) {
          case "get_build":
          case "load_build_file":
          case "load_build_xml":
            return buildInfo();
          case "list_slots":
            return { slots: [], activeItemSet: 1, weaponSet: 1, weaponSetCount: 2 };
          case "get_items":
            return { items: [], activeItemSet: 1 };
          case "list_item_sets":
            return { itemSets: [{ id: 1, title: "Default", active: true }], activeItemSet: 1 };
          case "get_skills":
            return { socketGroups: [], activeSkillSet: 1, skillSets: [{ id: 1, title: "Default", active: true }], mainSocketGroup: 1, socketSlots: null, weaponSetMains: null };
          case "get_tree_state":
            return {
              hasPath: false,
              treeVersion: "0_3",
              classId: 2,
              className: "Ranger",
              ascendClassId: 1,
              ascendClassName: "Deadeye",
              allocatedNodes: [],
              allocatedNodeCount: 0,
              grantedNodes: [],
              weaponSet1Nodes: [],
              weaponSet2Nodes: [],
              weaponSet3Nodes: [],
              weaponSetCount: 2,
              pointsUsed: 0,
              pointsMax: 123,
              activeSpec: 1,
            };
          case "list_specs":
            return { specs: [{ index: 1, title: "Default", active: true, className: "Ranger", ascendClassName: "Deadeye", nodes: 0 }], activeSpec: 1 };
          case "list_classes":
            return { classes: [], secondaryAscendancies: [] };
          case "get_loadouts":
            return { loadouts: [], active: null, tree: "" };
          case "loadout_table":
            return { trees: [], sets: { items: [], skills: [], config: [] } };
          case "get_sidebar":
            return { rows: [], warnings: [], rev: generation };
          case "sanity_check":
            return { findings: [], high: 0, medium: 0, low: 0, ignored: 0 };
          case "build_summary":
            return {
              characterLevel: 60,
              mainSkill: "Ice Shot",
              spirit: 100,
              spiritReserved: 60,
              charmsEquipped: 2,
              charmLimit: 3,
              fireResist: 75,
              coldResist: 75,
              lightningResist: 75,
              chaosResist: 10,
              passivePointsSpent: 90,
              passivePointsBudget: { min: 80, max: 123 },
            };
          default:
            return {};
        }
      };

      let cbId = 1;
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        metadata: { currentWindow: { label: "main" }, currentWebview: { windowLabel: "main", label: "main" } },
        transformCallback: () => cbId++,
        unregisterCallback: () => {},
        convertFileSrc: (filePath: string) => filePath,
        invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
          switch (cmd) {
            case "game_status":
              return { game: gameMode, firstRun: false };
            case "engine_status":
              return { state: "ready", message: null, boot_ms: 5, pob_root: "", user_dir: "" };
            case "app_paths":
              return {
                game: gameMode,
                pob_root: "",
                user_dir: "",
                builds_dir: "",
                default_builds_dir: "",
                sync: null,
                open_on_start: "E2E.xml",
                chat_allow: null,
                chat_log: null,
                chat_provider: null,
                chat_model: null,
                initial_view: "tools",
                chat_open: null,
                chat_ask: null,
              };
            case "build_file_game":
            case "build_xml_game":
              return gameMode;
            case "session_info":
              return { uncleanExit: false, safeMode: false };
            case "plugins_enabled":
            case "plugins_list":
            case "list_builds":
              return [];
            case "copied_items":
            case "copied_items_status":
            case "copied_items_state":
              return { epoch: 0, watching: false, items: [], error: null };
            case "index_builds":
              return {};
            case "mcp_status":
              return { enabled: false, running: false, port: 7315, token: "" };
            case "tree_art_status":
            case "game_data_status":
              return { state: "ready", done: 0, total: 0 };
            case "architect_round": {
              roundCalls.push({
                round: args.round,
                minElemResist: args.minElemResist,
                minChaosResist: args.minChaosResist,
              });
              if (failFirst && !failedOnce && args.round === 1) {
                failedOnce = true;
                throw "Simulated engine failure";
              }
              return { result: args.round === 2 ? round2Payload : round1Payload, elapsed_ms: 100 };
            }
            case "architect_apply": {
              applied.push({ mode: String(args.mode), xml: String(args.xml) });
              generation++;
              return { result: { ok: true }, elapsed_ms: 10 };
            }
            case "engine_call":
              return { result: handleEngine(String(args.method ?? "")), elapsed_ms: 1 };
            case "plugin:event|listen":
              return cbId++;
            case "plugin:window|inner_size":
              return { width: window.innerWidth, height: window.innerHeight };
            case "plugin:window|scale_factor":
              return window.devicePixelRatio || 1;
            default:
              return null;
          }
        },
      };
      (window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
        unregisterListener: () => {},
      };
    },
    { gameMode: game, failFirst: failRound1Once },
  );
}

test.beforeAll(() => {
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
});

test("Build Architect round 1, error recovery, round 2, apply toast, and zero pageerrors (PoE2)", async ({ page }) => {
  const pageErrors: string[] = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));

  await installArchitectMock(page, "poe2", true);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");

  // Open Architect tab under Tools -> Optimise.
  const archTab = page.getByRole("tab", { name: /Architect|Arquiteto/i });
  await expect(archTab).toBeVisible({ timeout: 15_000 });
  await archTab.click();

  // Verify configurable resistance targets default to 75 / 0 and are forwarded to both rounds.
  const elemInput = page.getByRole("spinbutton", { name: /Elem res %|Res\. elem %/i });
  const chaosInput = page.getByRole("spinbutton", { name: /Chaos res %|Res\. caos %/i });
  await expect(elemInput).toHaveValue("75");
  await expect(chaosInput).toHaveValue("0");
  await elemInput.fill("70");
  await chaosInput.fill("35");

  // First click simulates error -> displays alert banner cleanly.
  const startBtn = page.getByRole("button", { name: /Generate 3 branches|Gerar 3 ramos/i });
  await startBtn.click();
  await expect(page.locator(".arch-err")).toContainText("Simulated engine failure");

  // Retry succeeds -> renders 3 distinct branch cards with warnings & scores.
  await startBtn.click();
  const cards = page.locator(".bcard");
  await expect(cards).toHaveCount(3);
  await expect(page.locator(".warns")).toContainText("Evasion dropped 36%");
  await page.screenshot({ path: `${SCREENSHOT_DIR}/architect-r1.png` });

  // Pick Identity Balance -> Round 2 renders 3 refinements with anoint/flask/support details.
  await cards.nth(1).getByRole("button", { name: /Refine this branch|Refinar este ramo/i }).click();
  await expect(cards).toHaveCount(3);
  await expect(page.locator(".changes").nth(1)).toContainText("Deadly Draw");
  await expect(page.locator(".changes").nth(2)).toContainText("Ultimate Life Flask");
  await expect(page.locator(".changes").nth(2)).toContainText("Cold Penetration");
  await page.screenshot({ path: `${SCREENSHOT_DIR}/architect-r2.png` });

  // Branches with non-tree edits (anoint/flasks/supports) must hide "new tree tab" so changes are never dropped.
  await expect(cards.nth(0).getByRole("button", { name: /Apply as new tree tab|Nova aba de árvore/i })).toHaveCount(1);
  await expect(cards.nth(1).getByRole("button", { name: /Apply as new tree tab|Nova aba de árvore/i })).toHaveCount(0);
  await expect(cards.nth(2).getByRole("button", { name: /Apply as new tree tab|Nova aba de árvore/i })).toHaveCount(0);

  // Apply full branch (replace) -> toast appears & mock records exact mode.
  await cards.nth(1).getByRole("button", { name: /Apply all \(checkpoint\)|Aplicar tudo \(checkpoint\)/i }).click();
  await expect(page.locator(".toast.notice")).toBeVisible();
  const applied = await page.evaluate(() => (window as unknown as Record<string, unknown>).__architectApplied);
  expect(applied).toEqual([{ mode: "replace", xml: "<PathOfBuilding2><SwapSafe /></PathOfBuilding2>" }]);

  // Rerun round 2 button re-sends round 2 with updated resistance targets without restarting round 1.
  await chaosInput.fill("45");
  await page.getByRole("button", { name: /Rerun round 2|Reexecutar rodada 2/i }).click();
  await expect(cards).toHaveCount(3);

  // Back button returns cleanly to Round 1.
  await page.getByRole("button", { name: /^Back$|^Voltar$/i }).click();
  await expect(cards.first()).toContainText("Max Damage");

  const roundCalls = await page.evaluate(
    () => (window as unknown as Record<string, unknown>).__architectRoundCalls as Record<string, unknown>[],
  );
  expect(roundCalls).toEqual([
    { round: 1, minElemResist: 70, minChaosResist: 35 },
    { round: 1, minElemResist: 70, minChaosResist: 35 },
    { round: 2, minElemResist: 70, minChaosResist: 35 },
    { round: 2, minElemResist: 70, minChaosResist: 45 },
  ]);

  expect(pageErrors).toEqual([]);
});

test("Build Architect tab is hidden in PoE1", async ({ page }) => {
  await installArchitectMock(page, "poe1");
  await page.goto("/");
  await expect(page.getByRole("tab", { name: /Gear|Equip/i })).toBeVisible({ timeout: 15_000 });
  await expect(page.getByRole("tab", { name: /Architect|Arquiteto/i })).toHaveCount(0);
});
