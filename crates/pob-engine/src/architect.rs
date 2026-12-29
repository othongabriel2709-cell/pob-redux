//! Iterative Build Architect ("Arquiteto Evolutivo em Rodadas").
//!
//! Generates 3 distinct, PoB-verified branches per round on a disposable spare
//! engine without modifying the open build:
//! - Round 1: explores direction (`CombinedDPS`, `Identity`, `TotalEHP`).
//! - Round 2: refines a chosen Round 1 branch (aggressive weapon swap, safe
//!   weapon swap + anoint, and skill supports/flasks).
//!
//! Strictly PoE2-only and deterministic (no LLM required; zero config changes).

use std::collections::HashSet;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::pool::{plan_points, EnginePool};
use crate::{EngineHandle, Error, Result};

const DEFAULT_PRUNE_POINTS: u32 = 12;

const METRIC_FIELDS: &[&str] = &[
    "CombinedDPS",
    "TotalDPS",
    "TotalEHP",
    "PhysicalMaximumHitTaken",
    "Evasion",
    "EnergyShield",
    "Armour",
    "Life",
    "Mana",
    "Spirit",
    "MovementSpeedMod",
    "FireResist",
    "ColdResist",
    "LightningResist",
    "ChaosResist",
    "Str",
    "Dex",
    "Int",
    "ReqStr",
    "ReqDex",
    "ReqInt",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectMetrics {
    pub combined_dps: f64,
    pub total_ehp: f64,
    pub max_hit_phys: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub armour: f64,
    pub life: f64,
    pub mana: f64,
    pub spirit: f64,
    pub move_speed: f64,
    pub fire_resist: f64,
    pub cold_resist: f64,
    pub lightning_resist: f64,
    pub chaos_resist: f64,
    pub str_val: f64,
    pub dex_val: f64,
    pub int_val: f64,
    pub attr_deficit_str: f64,
    pub attr_deficit_dex: f64,
    pub attr_deficit_int: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectDelta {
    pub combined_dps: f64,
    pub total_ehp: f64,
    pub max_hit_phys: f64,
    pub evasion: f64,
    pub energy_shield: f64,
    pub life: f64,
    pub mana: f64,
    pub move_speed: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectBranch {
    pub id: String,
    pub label: String,
    pub summary: String,
    pub stat: String,
    pub xml: String,
    pub final_nodes: Vec<Value>,
    pub metrics: ArchitectMetrics,
    pub delta: ArchitectDelta,
    pub refund_count: u64,
    pub points_used: u64,
    pub swap_points_freed: i64,
    pub anoint_recommendation: Option<String>,
    pub flask_changes: Vec<String>,
    pub support_changes: Vec<String>,
    pub warnings: Vec<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectRound {
    pub round: u8,
    pub baseline: ArchitectMetrics,
    pub branches: Vec<ArchitectBranch>,
    pub ms: f64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchitectRoundOptions {
    pub keep_keystones: Option<bool>,
    pub keep_jewels: Option<bool>,
    pub budget: Option<u32>,
    pub min_elem_resist: Option<f64>,
    pub min_chaos_resist: Option<f64>,
}

impl ArchitectRoundOptions {
    fn clamp_target(v: Option<f64>, default: f64) -> f64 {
        match v {
            Some(n) if n.is_finite() => n.clamp(-60.0, 90.0),
            _ => default,
        }
    }

    fn elem_target(&self) -> f64 {
        Self::clamp_target(self.min_elem_resist, 75.0)
    }

    fn chaos_target(&self) -> f64 {
        Self::clamp_target(self.min_chaos_resist, 0.0)
    }
}

fn num(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn ensure_poe2(engine: &EngineHandle) -> Result<()> {
    let slots = engine.call("list_slots", Value::Null)?.result;
    let is_poe2 = slots
        .get("slots")
        .and_then(Value::as_array)
        .is_some_and(|arr| arr.iter().any(|s| s.get("lockedToAllSets").is_some()));
    if !is_poe2 {
        return Err(Error::Other("Build Architect is only supported in Path of Exile 2".into()));
    }
    Ok(())
}

fn save_xml(engine: &EngineHandle) -> Result<String> {
    engine
        .call("save_build_xml", Value::Null)?
        .result
        .get("xml")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::Other("save_build_xml returned no xml".into()))
}

fn read_metrics(engine: &EngineHandle) -> Result<ArchitectMetrics> {
    let res = engine.call("get_stats", json!({ "fields": METRIC_FIELDS }))?.result;
    let stats = res.get("stats").unwrap_or(&res);
    let str_val = num(stats, "Str");
    let dex_val = num(stats, "Dex");
    let int_val = num(stats, "Int");
    let req_str = num(stats, "ReqStr");
    let req_dex = num(stats, "ReqDex");
    let req_int = num(stats, "ReqInt");
    let combined_dps = {
        let c = num(stats, "CombinedDPS");
        if c > 0.0 { c } else { num(stats, "TotalDPS") }
    };
    Ok(ArchitectMetrics {
        combined_dps: round2(combined_dps),
        total_ehp: round2(num(stats, "TotalEHP")),
        max_hit_phys: round2(num(stats, "PhysicalMaximumHitTaken")),
        evasion: round2(num(stats, "Evasion")),
        energy_shield: round2(num(stats, "EnergyShield")),
        armour: round2(num(stats, "Armour")),
        life: round2(num(stats, "Life")),
        mana: round2(num(stats, "Mana")),
        spirit: round2(num(stats, "Spirit")),
        move_speed: round2(num(stats, "MovementSpeedMod")),
        fire_resist: round2(num(stats, "FireResist")),
        cold_resist: round2(num(stats, "ColdResist")),
        lightning_resist: round2(num(stats, "LightningResist")),
        chaos_resist: round2(num(stats, "ChaosResist")),
        str_val: round2(str_val),
        dex_val: round2(dex_val),
        int_val: round2(int_val),
        attr_deficit_str: (req_str - str_val).max(0.0).round(),
        attr_deficit_dex: (req_dex - dex_val).max(0.0).round(),
        attr_deficit_int: (req_int - int_val).max(0.0).round(),
    })
}

fn calc_delta(base: &ArchitectMetrics, next: &ArchitectMetrics) -> ArchitectDelta {
    ArchitectDelta {
        combined_dps: round2(next.combined_dps - base.combined_dps),
        total_ehp: round2(next.total_ehp - base.total_ehp),
        max_hit_phys: round2(next.max_hit_phys - base.max_hit_phys),
        evasion: round2(next.evasion - base.evasion),
        energy_shield: round2(next.energy_shield - base.energy_shield),
        life: round2(next.life - base.life),
        mana: round2(next.mana - base.mana),
        move_speed: round2(next.move_speed - base.move_speed),
    }
}

fn collect_warnings(
    engine: &EngineHandle,
    base: &ArchitectMetrics,
    m: &ArchitectMetrics,
    min_elem: f64,
    min_chaos: f64,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if m.attr_deficit_str > 0.0 || m.attr_deficit_dex > 0.0 || m.attr_deficit_int > 0.0 {
        let mut parts = Vec::new();
        if m.attr_deficit_str > 0.0 {
            parts.push(format!("{} Str", m.attr_deficit_str as i64));
        }
        if m.attr_deficit_dex > 0.0 {
            parts.push(format!("{} Dex", m.attr_deficit_dex as i64));
        }
        if m.attr_deficit_int > 0.0 {
            parts.push(format!("{} Int", m.attr_deficit_int as i64));
        }
        warnings.push(format!("Attribute deficit: {}", parts.join(", ")));
    }
    if base.evasion > 500.0 && m.evasion < base.evasion * 0.7 {
        warnings.push(format!("Evasion dropped {:.0}%", (1.0 - m.evasion / base.evasion) * 100.0));
    }
    if base.energy_shield > 300.0 && m.energy_shield < base.energy_shield * 0.7 {
        warnings.push(format!("Energy Shield dropped {:.0}%", (1.0 - m.energy_shield / base.energy_shield) * 100.0));
    }
    if min_elem > -60.0 && (m.fire_resist < min_elem || m.cold_resist < min_elem || m.lightning_resist < min_elem) {
        warnings.push(format!("Elemental resistances below {:.0}%", min_elem));
    }
    if min_chaos > -60.0 && m.chaos_resist < min_chaos {
        warnings.push(format!("Chaos resistance below {:.0}%", min_chaos));
    }
    if let Ok(sc) = engine.call("sanity_check", Value::Null) {
        if let Some(findings) = sc.result.get("findings").and_then(Value::as_array) {
            for f in findings {
                if f.get("ignored").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                if f.get("severity").and_then(Value::as_str) == Some("high") {
                    if let Some(msg) = f.get("message").and_then(Value::as_str) {
                        if warnings.len() < 5 {
                            warnings.push(msg.to_string());
                        }
                    }
                }
            }
        }
    }
    warnings
}

fn score_branch(
    base: &ArchitectMetrics,
    m: &ArchitectMetrics,
    warnings: &[String],
    min_elem: f64,
    min_chaos: f64,
) -> f64 {
    // Log-ratio scoring prevents extreme EHP spikes from masking a severe DPS collapse.
    let dps_log = if base.combined_dps > 1.0 {
        (m.combined_dps.max(1.0) / base.combined_dps).ln()
    } else if m.combined_dps > base.combined_dps {
        0.1
    } else {
        0.0
    };
    let ehp_log = if base.total_ehp > 1.0 {
        (m.total_ehp.max(1.0) / base.total_ehp).ln()
    } else {
        0.0
    };
    let collapse_penalty = if base.combined_dps > 1.0 && m.combined_dps < base.combined_dps * 0.5 {
        0.35
    } else {
        0.0
    };
    let attr_penalty = if m.attr_deficit_str > 0.0 || m.attr_deficit_dex > 0.0 || m.attr_deficit_int > 0.0 {
        0.25
    } else {
        0.0
    };
    let elem_penalty = if min_elem > -60.0 && (m.fire_resist < min_elem || m.cold_resist < min_elem || m.lightning_resist < min_elem) {
        0.15
    } else {
        0.0
    };
    let chaos_penalty = if min_chaos > -60.0 && m.chaos_resist < min_chaos {
        0.08
    } else {
        0.0
    };
    let warn_penalty = (warnings.len() as f64) * 0.03;
    round2((dps_log * 0.55 + ehp_log * 0.45 - collapse_penalty - attr_penalty - elem_penalty - chaos_penalty - warn_penalty) * 100.0)
}

fn node_signature(nodes: &[Value]) -> Vec<i64> {
    let mut ids: Vec<i64> = nodes.iter().filter_map(|n| n.get("id").and_then(Value::as_i64)).collect();
    ids.sort_unstable();
    ids
}

fn current_final_nodes(engine: &EngineHandle) -> Vec<Value> {
    engine
        .call("rebuild_snapshot", Value::Null)
        .ok()
        .and_then(|r| r.result.get("finalNodes").cloned())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

fn tree_points_used(engine: &EngineHandle) -> u64 {
    engine
        .call("get_tree_state", Value::Null)
        .ok()
        .and_then(|r| r.result.get("pointsUsed").and_then(Value::as_u64))
        .unwrap_or(0)
}

fn spirit_unreserved(engine: &EngineHandle) -> f64 {
    engine
        .call("get_stats", json!({ "fields": ["SpiritUnreserved"] }))
        .ok()
        .map(|r| {
            let stats = r.result.get("stats").unwrap_or(&r.result);
            num(stats, "SpiritUnreserved")
        })
        .unwrap_or(0.0)
}

fn equipped_amulet_id(engine: &EngineHandle) -> Option<i64> {
    let slots = engine.call("list_slots", Value::Null).ok()?.result;
    let arr = slots.get("slots")?.as_array()?;
    for s in arr {
        if s.get("slot").and_then(Value::as_str) == Some("Amulet") {
            let id = s.get("itemId").and_then(Value::as_i64).unwrap_or(0);
            if id > 0 {
                return Some(id);
            }
        }
    }
    None
}

fn fix_attributes(engine: &EngineHandle) -> u64 {
    engine
        .call("fix_rebuild_attributes", Value::Null)
        .ok()
        .and_then(|r| r.result.get("filled").and_then(Value::as_u64))
        .unwrap_or(0)
}

fn spend_points(engine: &EngineHandle, pool: &EnginePool, stat: &str, budget: u32) -> Result<u64> {
    if budget == 0 {
        return Ok(fix_attributes(engine));
    }
    let plan = plan_points(engine, pool, stat, budget)?;
    if let Some(picks) = plan.get("picks").and_then(Value::as_array) {
        for pick in picks {
            if let Some(pid) = pick.get("id").and_then(Value::as_f64).map(|f| f as i64) {
                let _ = engine.call("plan_alloc", json!({ "id": pid }));
            }
        }
    }
    let _ = engine.call("refresh", Value::Null);
    Ok(fix_attributes(engine))
}

fn has_attr_deficit(m: &ArchitectMetrics) -> bool {
    m.attr_deficit_str > 0.0 || m.attr_deficit_dex > 0.0 || m.attr_deficit_int > 0.0
}

fn meets_res_targets(m: &ArchitectMetrics, min_elem: f64, min_chaos: f64) -> bool {
    let elem_ok = min_elem <= -60.0
        || (m.fire_resist >= min_elem && m.cold_resist >= min_elem && m.lightning_resist >= min_elem);
    let chaos_ok = min_chaos <= -60.0 || m.chaos_resist >= min_chaos;
    elem_ok && chaos_ok
}

fn apply_swap_steps(engine: &EngineHandle, keep_defences: bool, allow_tradeoff: bool) -> i64 {
    let Ok(r) = engine.call(
        "suggest_weapon_swap",
        json!({ "keepDefences": keep_defences, "allowTradeoff": allow_tradeoff }),
    ) else {
        return 0;
    };
    let ws = r.result;
    let freed = ws.get("pointsFreed").and_then(Value::as_i64).unwrap_or(0);
    if freed <= 0 {
        return 0;
    }
    let Some(steps) = ws.get("steps").and_then(Value::as_array) else {
        return 0;
    };
    let backup = save_xml(engine).ok();
    let mut failed = false;
    for step in steps {
        let Some(id) = step.get("id").and_then(Value::as_i64) else { continue };
        let res = match step.get("action").and_then(Value::as_str) {
            Some("dealloc") => engine.call("dealloc_node", json!({ "id": id })),
            Some("alloc") => {
                let mode = step.get("weaponSet").and_then(Value::as_i64).unwrap_or(0);
                engine.call("alloc_node", json!({ "id": id, "weaponSet": mode }))
            }
            _ => continue,
        };
        if res.is_err() {
            failed = true;
            break;
        }
    }
    if failed {
        if let Some(xml) = backup {
            let _ = engine.call("load_build_xml", json!({ "xml": xml, "name": "architect-preview" }));
        }
        return 0;
    }
    let _ = engine.call("refresh", Value::Null);
    let _ = fix_attributes(engine);
    freed
}

fn pct_str(base: f64, delta: f64) -> String {
    if base.abs() < 1.0 {
        return format!("{delta:+.0}");
    }
    format!("{:+.1}%", (delta / base) * 100.0)
}

fn evolve_round_1_branch(
    spare: &EngineHandle,
    seed_xml: &str,
    pool: &EnginePool,
    base_metrics: &ArchitectMetrics,
    base_spirit_unres: f64,
    base_warnings: &[String],
    base_sig: &[i64],
    id: &str,
    label: &str,
    stat: &str,
    prune_count: u32,
    with_swap: bool,
    opts: &ArchitectRoundOptions,
) -> Result<ArchitectBranch> {
    let min_elem = opts.elem_target();
    let min_chaos = opts.chaos_target();
    let tb = Instant::now();
    spare.call("load_build_xml", json!({ "xml": seed_xml, "name": format!("architect-{id}") }))?;
    let prune = spare
        .call(
            "architect_prune_weakest",
            json!({
                "stat": stat,
                "maxRefunds": prune_count,
                "keepKeystones": opts.keep_keystones.unwrap_or(true),
                "keepJewels": opts.keep_jewels.unwrap_or(true),
                "minElemResist": min_elem,
                "minChaosResist": min_chaos,
            }),
        )?
        .result;
    let tp = tb.elapsed().as_secs_f64() * 1000.0;
    let freed = prune.get("freed").and_then(Value::as_u64).unwrap_or(0) as u32;
    let budget = opts.budget.map(|b| b.min(40)).unwrap_or(freed);

    let mut filled_attrs = spend_points(spare, pool, stat, budget)?;
    let tplan = tb.elapsed().as_secs_f64() * 1000.0 - tp;

    let swap_freed = if with_swap { apply_swap_steps(spare, true, false) } else { 0 };
    if swap_freed > 0 {
        filled_attrs += spend_points(spare, pool, stat, (swap_freed as u32).min(24))?;
    }
    let candidate_metrics = read_metrics(spare)?;
    let cand_spirit_unres = spirit_unreserved(spare);
    let cand_warnings = collect_warnings(spare, base_metrics, &candidate_metrics, min_elem, min_chaos);
    let base_score = score_branch(base_metrics, base_metrics, base_warnings, min_elem, min_chaos);
    let cand_score = score_branch(base_metrics, &candidate_metrics, &cand_warnings, min_elem, min_chaos);

    let new_deficit = !has_attr_deficit(base_metrics) && has_attr_deficit(&candidate_metrics);
    let new_neg_spirit = base_spirit_unres >= 0.0 && cand_spirit_unres < 0.0;
    let new_res_break = meets_res_targets(base_metrics, min_elem, min_chaos)
        && !meets_res_targets(&candidate_metrics, min_elem, min_chaos);
    let safe_guards = !new_deficit && !new_neg_spirit && !new_res_break;

    let improved = safe_guards
        && match id {
            "dps" => {
                candidate_metrics.combined_dps > base_metrics.combined_dps + 0.5
                    && (base_metrics.total_ehp <= 1.0 || candidate_metrics.total_ehp >= base_metrics.total_ehp * 0.7)
            }
            "ehp" => {
                candidate_metrics.total_ehp > base_metrics.total_ehp + 0.5
                    && (base_metrics.combined_dps <= 1.0 || candidate_metrics.combined_dps >= base_metrics.combined_dps * 0.7)
            }
            _ => cand_score > base_score + 0.05,
        };

    let (branch_xml, metrics, final_nodes, points_used, warnings, score, refund_count, effective_swap) = if improved {
        (
            save_xml(spare)?,
            candidate_metrics,
            current_final_nodes(spare),
            tree_points_used(spare),
            cand_warnings,
            cand_score,
            freed as u64,
            swap_freed,
        )
    } else {
        // Never return a mutation worse than the user's real connected tree.
        spare.call("load_build_xml", json!({ "xml": seed_xml, "name": format!("architect-{id}-keep") }))?;
        (
            seed_xml.to_string(),
            base_metrics.clone(),
            current_final_nodes(spare),
            tree_points_used(spare),
            base_warnings.to_vec(),
            base_score,
            0,
            0,
        )
    };

    let delta = calc_delta(base_metrics, &metrics);
    let nodes_changed = node_signature(&final_nodes) != base_sig || filled_attrs > 0;
    log::info!(
        "architect r1 [{id}] prune={tp:.0}ms plan={tplan:.0}ms total={:.0}ms freed={freed} swap={effective_swap} filled_attrs={filled_attrs} improved={improved}",
        tb.elapsed().as_secs_f64() * 1000.0
    );
    let summary = if !nodes_changed && refund_count == 0 && effective_swap == 0 {
        "Current tree is already optimal for this window".into()
    } else {
        format!(
            "DPS {} | EHP {} | MaxHit {}",
            pct_str(base_metrics.combined_dps, delta.combined_dps),
            pct_str(base_metrics.total_ehp, delta.total_ehp),
            pct_str(base_metrics.max_hit_phys, delta.max_hit_phys),
        )
    };
    Ok(ArchitectBranch {
        id: id.into(),
        label: label.into(),
        summary,
        stat: stat.into(),
        xml: branch_xml,
        points_used,
        final_nodes,
        metrics,
        delta,
        refund_count,
        swap_points_freed: effective_swap,
        anoint_recommendation: None,
        flask_changes: Vec::new(),
        support_changes: Vec::new(),
        warnings,
        score,
    })
}

/// Round 1: evolve 3 direction branches (`CombinedDPS`, `Identity`, `TotalEHP`)
/// directly from the open PoE2 build's connected tree (pruning weakest leaves
/// instead of wiping all points), reusing a single spare engine across all branches.
pub fn run_round_1(engine: &EngineHandle, pool: &EnginePool, opts: ArchitectRoundOptions) -> Result<ArchitectRound> {
    let t0 = Instant::now();
    ensure_poe2(engine)?;
    let seed_xml = save_xml(engine)?;
    let baseline = read_metrics(engine)?;
    let base_spirit_unres = spirit_unreserved(engine);
    let base_warnings = collect_warnings(engine, &baseline, &baseline, opts.elem_target(), opts.chaos_target());
    let base_sig = node_signature(&current_final_nodes(engine));
    // Boot ONE reusable spare engine for all 3 branches (avoids 3x LuaJIT startup overhead).
    let spare = pool.spare();

    let specs = [
        ("dps", "Max Damage", "CombinedDPS", true),
        ("identity", "Identity Balance", "Identity", true),
        ("ehp", "Survivability", "TotalEHP", true),
    ];

    let mut branches = Vec::with_capacity(3);
    let mut seen: HashSet<Vec<i64>> = HashSet::new();
    for (id, label, stat, with_swap) in specs {
        let mut branch = evolve_round_1_branch(
            &spare,
            &seed_xml,
            pool,
            &baseline,
            base_spirit_unres,
            &base_warnings,
            &base_sig,
            id,
            label,
            stat,
            DEFAULT_PRUNE_POINTS,
            with_swap,
            &opts,
        )?;
        let mut sig = node_signature(&branch.final_nodes);
        if seen.contains(&sig) {
            let alt_prune = DEFAULT_PRUNE_POINTS + 6;
            if let Ok(alt) = evolve_round_1_branch(
                &spare,
                &seed_xml,
                pool,
                &baseline,
                base_spirit_unres,
                &base_warnings,
                &base_sig,
                id,
                label,
                stat,
                alt_prune,
                with_swap,
                &opts,
            ) {
                let alt_sig = node_signature(&alt.final_nodes);
                if !seen.contains(&alt_sig) && alt.score >= branch.score {
                    sig = alt_sig;
                    branch = alt;
                }
            }
        }
        seen.insert(sig);
        branches.push(branch);
    }

    Ok(ArchitectRound {
        round: 1,
        baseline,
        branches,
        ms: round2(t0.elapsed().as_secs_f64() * 1000.0),
    })
}

/// Round 2: refine a chosen Round 1 branch XML into 3 distinct mechanic variants
/// on a single reusable spare engine, never mutating the open build.
pub fn run_round_2(engine: &EngineHandle, pool: &EnginePool, seed_xml: &str) -> Result<ArchitectRound> {
    run_round_2_with(engine, pool, seed_xml, 75.0, 0.0)
}

pub fn run_round_2_with(
    engine: &EngineHandle,
    pool: &EnginePool,
    seed_xml: &str,
    min_elem: f64,
    min_chaos: f64,
) -> Result<ArchitectRound> {
    let t0 = Instant::now();
    ensure_poe2(engine)?;
    let min_elem = ArchitectRoundOptions::clamp_target(Some(min_elem), 75.0);
    let min_chaos = ArchitectRoundOptions::clamp_target(Some(min_chaos), 0.0);
    let spare = pool.spare();
    spare.call("load_build_xml", json!({ "xml": seed_xml, "name": "architect-r2-base" }))?;
    let baseline = read_metrics(&spare)?;

    let mut branches = Vec::with_capacity(3);

    // A: Aggressive weapon swap (may trade defences for higher net gain) + spend freed points.
    let freed_a = apply_swap_steps(&spare, false, true);
    if freed_a > 0 {
        let _ = spend_points(&spare, pool, "Identity", (freed_a as u32).min(24));
    }
    let xml_a = save_xml(&spare)?;
    let m_a = read_metrics(&spare)?;
    let d_a = calc_delta(&baseline, &m_a);
    let w_a = collect_warnings(&spare, &baseline, &m_a, min_elem, min_chaos);
    let nodes_a = current_final_nodes(&spare);
    let pts_a = tree_points_used(&spare);
    branches.push(ArchitectBranch {
        id: "swap_aggressive".into(),
        label: "Aggressive Swap".into(),
        summary: if freed_a > 0 {
            format!("Freed {freed_a} pts | DPS {} | EHP {}", pct_str(baseline.combined_dps, d_a.combined_dps), pct_str(baseline.total_ehp, d_a.total_ehp))
        } else {
            "No higher-gain tradeoff swap found".into()
        },
        stat: "weapon_swap_tradeoff".into(),
        xml: xml_a,
        final_nodes: nodes_a,
        metrics: m_a.clone(),
        delta: d_a,
        refund_count: 0,
        points_used: pts_a,
        swap_points_freed: freed_a,
        anoint_recommendation: None,
        flask_changes: Vec::new(),
        support_changes: Vec::new(),
        warnings: w_a.clone(),
        score: score_branch(&baseline, &m_a, &w_a, min_elem, min_chaos),
    });

    // B: Safe weapon swap + real amulet anoint application (only when an amulet is equipped).
    spare.call("load_build_xml", json!({ "xml": seed_xml, "name": "architect-r2-safe" }))?;
    let freed_b = apply_swap_steps(&spare, true, false);
    if freed_b > 0 {
        let _ = spend_points(&spare, pool, "Identity", (freed_b as u32).min(24));
    }
    let amulet_id = equipped_amulet_id(&spare);
    let anoint_rec = if let Some(aid) = amulet_id {
        spare
            .call("suggest_anoint", json!({ "preset": "balanced", "limit": 1 }))
            .ok()
            .and_then(|r| r.result.get("suggestions").and_then(Value::as_array).cloned())
            .and_then(|arr| arr.into_iter().next())
            .and_then(|top| {
                let node_id = top.get("id").and_then(Value::as_i64)?;
                let name = top.get("name").and_then(Value::as_str)?;
                let dps = top.get("delta").and_then(|d| d.get("CombinedDPS")).and_then(Value::as_f64);
                spare
                    .call("set_item_anoint", json!({ "itemId": aid, "nodeId": node_id, "slot": 1 }))
                    .ok()?;
                let _ = spare.call("refresh", Value::Null);
                Some(match dps {
                    Some(g) => format!("{name} ({g:+.0} DPS)"),
                    None => name.to_string(),
                })
            })
    } else {
        None
    };
    let xml_b = save_xml(&spare)?;
    let m_b = read_metrics(&spare)?;
    let d_b = calc_delta(&baseline, &m_b);
    let w_b = collect_warnings(&spare, &baseline, &m_b, min_elem, min_chaos);
    let nodes_b = current_final_nodes(&spare);
    let pts_b = tree_points_used(&spare);
    branches.push(ArchitectBranch {
        id: "swap_safe_anoint".into(),
        label: "Safe Swap + Anoint".into(),
        summary: match (&anoint_rec, amulet_id) {
            (Some(a), _) => format!("Freed {freed_b} pts | Anoint: {a}"),
            (None, None) => format!("Freed {freed_b} pts | No amulet equipped"),
            (None, Some(_)) => format!("Freed {freed_b} pts | Defences preserved"),
        },
        stat: "weapon_swap_safe".into(),
        xml: xml_b,
        final_nodes: nodes_b,
        metrics: m_b.clone(),
        delta: d_b,
        refund_count: 0,
        points_used: pts_b,
        swap_points_freed: freed_b,
        anoint_recommendation: anoint_rec,
        flask_changes: Vec::new(),
        support_changes: Vec::new(),
        warnings: w_b.clone(),
        score: score_branch(&baseline, &m_b, &w_b, min_elem, min_chaos),
    });

    // C: Support gem scan + flask/charm optimisation (applied directly on the spare engine).
    spare.call("load_build_xml", json!({ "xml": seed_xml, "name": "architect-r2-flasks" }))?;
    let mut flask_changes = Vec::new();
    if let Ok(fr) = spare.call("optimise_flasks", json!({ "preset": "balanced", "range": 0.8 })) {
        if let Some(props) = fr.result.get("proposals").and_then(Value::as_array) {
            for p in props {
                let Some(slot) = p.get("slot").and_then(Value::as_str) else { continue };
                let Some(base) = p.get("base").and_then(Value::as_str) else { continue };
                let Some(raw) = p.get("raw").and_then(Value::as_str) else { continue };
                if spare.call("equip_item_raw", json!({ "slot": slot, "text": raw })).is_ok() {
                    flask_changes.push(format!("{slot}: {base}"));
                }
            }
        }
    }
    let mut support_changes = Vec::new();
    if let Ok(info) = spare.call("get_build", Value::Null) {
        if let Some(main_group) = info.result.get("mainSocketGroup").and_then(Value::as_u64) {
            if let Ok(opt) = spare.call(
                "optimise_skills",
                json!({ "groups": [main_group], "metric": "CombinedDPS", "respectAttributes": true, "keepSustainable": true }),
            ) {
                if let Some(swaps) = opt.result.get("swaps").and_then(Value::as_array) {
                    let mut to_apply = Vec::new();
                    let mut labels = Vec::new();
                    for s in swaps.iter().take(3) {
                        let Some(from) = s.get("fromName").and_then(Value::as_str) else { continue };
                        let Some(to_obj) = s.get("to") else { continue };
                        let Some(to_name) = to_obj.get("name").and_then(Value::as_str) else { continue };
                        let Some(gid) = to_obj.get("gemId").and_then(Value::as_str) else { continue };
                        let Some(gi) = s.get("groupIndex").and_then(Value::as_u64) else { continue };
                        let Some(idx) = s.get("gemIndex").and_then(Value::as_u64) else { continue };
                        let mut entry = json!({ "groupIndex": gi, "gemIndex": idx, "gemId": gid });
                        if let Some(lvl) = to_obj.get("level").and_then(Value::as_u64) {
                            entry["level"] = json!(lvl);
                        }
                        if let Some(q) = to_obj.get("quality").and_then(Value::as_u64) {
                            entry["quality"] = json!(q);
                        }
                        to_apply.push(entry);
                        labels.push(format!("{from} -> {to_name}"));
                    }
                    if !to_apply.is_empty()
                        && spare.call("apply_skill_swaps", json!({ "swaps": to_apply })).is_ok()
                    {
                        support_changes = labels;
                    }
                }
            }
        }
    }
    let _ = spare.call("refresh", Value::Null);
    let _ = fix_attributes(&spare);
    let xml_c = save_xml(&spare)?;
    let m_c = read_metrics(&spare)?;
    let d_c = calc_delta(&baseline, &m_c);
    let w_c = collect_warnings(&spare, &baseline, &m_c, min_elem, min_chaos);
    let nodes_c = current_final_nodes(&spare);
    let pts_c = tree_points_used(&spare);
    branches.push(ArchitectBranch {
        id: "skills_flasks".into(),
        label: "Flasks & Supports".into(),
        summary: format!(
            "{} flask/charm | {} support(s) | DPS {} | EHP {}",
            flask_changes.len(),
            support_changes.len(),
            pct_str(baseline.combined_dps, d_c.combined_dps),
            pct_str(baseline.total_ehp, d_c.total_ehp),
        ),
        stat: "flasks_and_supports".into(),
        xml: xml_c,
        final_nodes: nodes_c,
        metrics: m_c.clone(),
        delta: d_c,
        refund_count: 0,
        points_used: pts_c,
        swap_points_freed: 0,
        anoint_recommendation: None,
        flask_changes,
        support_changes,
        warnings: w_c.clone(),
        score: score_branch(&baseline, &m_c, &w_c, min_elem, min_chaos),
    });

    Ok(ArchitectRound {
        round: 2,
        baseline,
        branches,
        ms: round2(t0.elapsed().as_secs_f64() * 1000.0),
    })
}

/// Apply an Architect branch safely to the main engine after creating a checkpoint.
/// - `"new_spec"`: adds a parallel passive tree tab (keeps the original spec intact).
/// - `"replace"`: loads the branch XML (tree + flasks/swap refinements) over the current build.
pub fn apply_branch(engine: &EngineHandle, xml: &str, final_nodes: &[Value], mode: &str) -> Result<Value> {
    ensure_poe2(engine)?;
    if mode != "new_spec" && mode != "replace" {
        return Err(Error::Other("mode must be 'new_spec' or 'replace'".into()));
    }
    let _ = engine.call("checkpoint", json!({ "label": "before-architect-apply" }));
    if mode == "new_spec" {
        let res = engine.call(
            "apply_rebuild",
            json!({ "mode": "new_spec", "title": "Architect", "finalNodes": final_nodes }),
        )?;
        Ok(res.result)
    } else {
        let res = engine.call("load_build_xml", json!({ "xml": xml, "name": "Architect Build" }))?;
        Ok(res.result)
    }
}
