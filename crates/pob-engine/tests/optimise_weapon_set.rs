use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-opt-ws-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn optimise_gear_supports_weapon_swap_slots_in_poe2() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon swap gear opt" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    let idx = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap() as usize;
    call(&engine, "add_gem", json!({ "groupIndex": idx, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": idx }));
    call(&engine, "set_weapon_set_quiet", json!({ "set": 2 }));

    let res = call(&engine, "optimise_gear", json!({ "slots": ["Weapon 1 Swap", "Weapon 2 Swap"] }));
    let props = res["proposals"].as_array().expect("proposals array");
    assert!(
        props.iter().any(|p| p["slot"] == "Weapon 1 Swap"),
        "expected Weapon 1 Swap proposal: {res}"
    );

    // Equip the proposed weapon on Swap and verify optimise_skills runs cleanly under weapon set 2.
    let w1_raw = props.iter().find(|p| p["slot"] == "Weapon 1 Swap").unwrap()["raw"].as_str().unwrap();
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1 Swap", "text": w1_raw }));
    let sk = call(&engine, "optimise_skills", json!({ "groups": [idx], "topK": 2 }));
    assert!(sk.get("groups").is_some() || sk.get("swaps").is_some(), "unexpected optimise_skills result: {sk}");
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn weapon_set_optimisation_rejects_poe1() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 ws opt" }));
    assert!(engine.call("set_weapon_set_quiet", &json!({ "set": 2 })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
