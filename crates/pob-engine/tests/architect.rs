use std::path::PathBuf;

use pob_engine::architect::{apply_branch, run_round_1, run_round_2, run_round_2_with, ArchitectRoundOptions};
use pob_engine::{EngineConfig, EngineHandle, EnginePool};
use serde_json::{json, Value};

fn boot(game: &str) -> Option<(EngineHandle, EnginePool, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-architect-{game}-{}", std::process::id()));
    let cfg = EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None };
    let engine = EngineHandle::spawn(cfg.clone());
    engine.wait_ready().expect("boot");
    let pool = EnginePool::new(cfg, 2);
    Some((engine, pool, user_dir))
}

#[test]
fn architect_rounds_run_purely_and_apply_safely_in_poe2() {
    let Some((engine, pool, user_dir)) = boot("pob") else { return };
    engine.call("new_build", json!({ "name": "Architect Test", "class": "Ranger", "ascendancy": "Deadeye" })).unwrap();
    engine.call("set_level", json!({ "level": 30 })).unwrap();
    engine
        .call(
            "equip_item_raw",
            json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nTest Bow\nCrude Bow\nImplicits: 0\nAdds 12 to 20 Physical Damage" }),
        )
        .unwrap();
    let g1 = engine.call("add_socket_group", json!({})).unwrap().result["groupIndex"].as_u64().unwrap();
    engine.call("add_gem", json!({ "groupIndex": g1, "nameSpec": "Ice Shot" })).unwrap();
    engine.call("set_main_skill", json!({ "index": g1 })).unwrap();
    engine
        .call(
            "equip_item_raw",
            json!({ "slot": "Amulet", "text": "Rarity: Rare\nTest Amulet\nJade Amulet\nImplicits: 1\n+15 to Dexterity\n+40 to maximum Life" }),
        )
        .unwrap();

    let xml_before = engine.call("save_build_xml", Value::Null).unwrap().result["xml"].as_str().unwrap().to_string();
    let cfg_before = engine.call("get_config", Value::Null).unwrap().result;

    let r1 = run_round_1(
        &engine,
        &pool,
        ArchitectRoundOptions {
            keep_keystones: Some(true),
            keep_jewels: Some(true),
            budget: Some(25),
            min_elem_resist: None,
            min_chaos_resist: None,
        },
    )
    .expect("round 1");
    assert_eq!(r1.round, 1);
    assert_eq!(r1.branches.len(), 3);
    assert_eq!(
        r1.branches.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        vec!["dps", "identity", "ehp"]
    );
    for b in &r1.branches {
        assert!(!b.xml.is_empty());
        assert!(b.score.is_finite(), "score must be finite for {}", b.id);
        assert!(b.metrics.life > 100.0, "branch {} returned blank/level-1 life ({})", b.id, b.metrics.life);
        assert!(b.metrics.combined_dps.is_finite());
        assert!(
            b.metrics.dex_val > 20.0 || b.metrics.str_val > 20.0,
            "branch {} dropped attributes to fresh-character defaults",
            b.id
        );
    }

    // Open build must stay untouched after Round 1.
    let xml_after_r1 = engine.call("save_build_xml", Value::Null).unwrap().result["xml"].as_str().unwrap().to_string();
    assert_eq!(xml_after_r1, xml_before, "round 1 must not mutate the open build");

    let r2 = run_round_2(&engine, &pool, &r1.branches[1].xml).expect("round 2");
    assert_eq!(r2.round, 2);
    assert_eq!(r2.branches.len(), 3);
    assert_eq!(
        r2.branches.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(),
        vec!["swap_aggressive", "swap_safe_anoint", "skills_flasks"]
    );
    for b in &r2.branches {
        assert!(!b.xml.is_empty());
        assert!(b.score.is_finite(), "round 2 score must be finite for {}", b.id);
        assert!(
            !b.support_changes.iter().any(|s| s.contains("? -> ?")),
            "branch {} emitted malformed support swap {:?}",
            b.id,
            b.support_changes
        );
        if !b.final_nodes.is_empty() {
            assert!(b.points_used > 0 || r2.branches[0].points_used == 0, "round 2 {} points_used must reflect real tree points", b.id);
        }
    }
    // Anoint recommendation must exist and actually be applied to the amulet XML.
    let rec = r2.branches[1]
        .anoint_recommendation
        .as_deref()
        .expect("expected anoint recommendation when an amulet is equipped");
    let name = rec.split(" (").next().unwrap_or(rec);
    assert!(
        r2.branches[1].xml.contains(&format!("Allocates {name}")),
        "expected anoint 'Allocates {name}' to be applied in XML"
    );
    // Flask/charm proposals must actually be equipped in the branch XML (not read-only).
    if !r2.branches[2].flask_changes.is_empty() {
        assert_ne!(
            r2.branches[2].xml, r1.branches[1].xml,
            "flask/charm branch XML should change when upgrades were applied"
        );
    }
    // No blank unchosen travel attribute nodes after fill pass in apply_rebuild.
    for entry in &r1.branches[0].final_nodes {
        if entry.get("attr").is_some() {
            assert!(entry.get("attr").and_then(Value::as_u64).unwrap_or(0) > 0);
        }
    }

    // Custom chaos resistance target: requiring 75% chaos on a low-chaos build emits a warning and lowers score.
    let r2_low_chaos = run_round_2_with(&engine, &pool, &r1.branches[1].xml, 75.0, -60.0).expect("round 2 low chaos");
    let r2_high_chaos = run_round_2_with(&engine, &pool, &r1.branches[1].xml, 75.0, 75.0).expect("round 2 high chaos");
    if r2_high_chaos.branches[0].metrics.chaos_resist < 75.0 {
        assert!(
            r2_high_chaos.branches[0].warnings.iter().any(|w| w.contains("Chaos resistance below 75%")),
            "expected chaos warning when target is 75%, got {:?}",
            r2_high_chaos.branches[0].warnings
        );
        assert!(
            !r2_low_chaos.branches[0].warnings.iter().any(|w| w.contains("Chaos resistance below")),
            "did not expect chaos warning when target is -60%"
        );
        assert!(r2_high_chaos.branches[0].score < r2_low_chaos.branches[0].score);
    }

    // Config must remain untouched (no PoB-warrior mutations).
    let cfg_after = engine.call("get_config", Value::Null).unwrap().result;
    assert_eq!(cfg_after, cfg_before, "architect must not alter build config");

    // Invalid apply mode must fail explicitly.
    let chosen = &r2.branches[1];
    assert!(apply_branch(&engine, &chosen.xml, &chosen.final_nodes, "invalid").is_err());

    // Apply in new_spec mode creates a parallel spec without wiping the original spec.
    apply_branch(&engine, &chosen.xml, &chosen.final_nodes, "new_spec").expect("apply new_spec");
    let specs = engine.call("list_specs", Value::Null).unwrap().result;
    assert!(specs["specs"].as_array().unwrap().len() >= 2, "expected new_spec to add a spec tab");

    // Apply in replace mode succeeds and leaves a valid build open.
    apply_branch(&engine, &chosen.xml, &chosen.final_nodes, "replace").expect("apply replace");
    let after_replace = engine.call("get_stats", json!({ "fields": ["Life", "CombinedDPS"] })).unwrap().result;
    assert!(after_replace["Life"].as_f64().unwrap_or(0.0) > 0.0 || after_replace["stats"]["Life"].as_f64().unwrap_or(0.0) > 0.0);

    // Without an amulet equipped, Round 2 B must not emit an anoint recommendation.
    engine.call("new_build", json!({ "name": "No Amulet Check", "class": "Ranger", "ascendancy": "Deadeye" })).unwrap();
    engine.call("set_level", json!({ "level": 30 })).unwrap();
    let no_amulet_xml = engine.call("save_build_xml", Value::Null).unwrap().result["xml"].as_str().unwrap().to_string();
    let r2_no_am = run_round_2(&engine, &pool, &no_amulet_xml).expect("r2 no amulet");
    assert!(
        r2_no_am.branches[1].anoint_recommendation.is_none(),
        "did not expect anoint recommendation without amulet, got {:?}",
        r2_no_am.branches[1].anoint_recommendation
    );

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn architect_rejects_poe1() {
    let Some((engine, pool, user_dir)) = boot("pob1") else { return };
    engine.call("new_build", json!({ "name": "PoE1 Architect Check" })).unwrap();
    let res = run_round_1(
        &engine,
        &pool,
        ArchitectRoundOptions {
            keep_keystones: None,
            keep_jewels: None,
            budget: Some(15),
            min_elem_resist: None,
            min_chaos_resist: None,
        },
    );
    assert!(res.is_err(), "architect must reject PoE1 builds");
    let _ = std::fs::remove_dir_all(user_dir);
}
