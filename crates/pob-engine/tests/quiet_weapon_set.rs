use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-quiet-ws-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn quiet_weapon_set_switch_updates_calculation_without_marking_unsaved() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Quiet weapon set switch" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Normal\nWooden Club" }));
    call(
        &engine,
        "equip_item_raw",
        json!({ "slot": "Weapon 1 Swap", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 50 to 100 Physical Damage" }),
    );
    let idx = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap() as usize;
    call(&engine, "add_gem", json!({ "groupIndex": idx, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": idx }));

    let hit = || engine.eval("return launch.main.modes.BUILD.calcsTab.mainOutput.AverageDamage").unwrap().as_f64().unwrap();
    let set1_hit = hit();

    // Mark clean so we can verify quiet switching preserves modFlag == false.
    engine.eval("launch.main.modes.BUILD.modFlag = false").unwrap();
    let prev = call(&engine, "set_weapon_set_quiet", json!({ "set": 2 }));
    assert_eq!(prev["set"], 1);
    assert_eq!(prev["changed"], true);
    assert_eq!(prev["modFlag"], false);
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(false));
    let set2_hit = hit();
    assert!(set2_hit > set1_hit * 2.0, "set 2 hit {set2_hit} should exceed set 1 hit {set1_hit}");

    // Switching to the already-active set (2) is a no-op.
    let same = call(&engine, "set_weapon_set_quiet", json!({ "set": 2 }));
    assert_eq!(same["changed"], false);
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(false));

    // JSON nulls on a real switch must not clear modFlag, mainSocketGroup, or skill_number.
    call(
        &engine,
        "set_weapon_set_quiet",
        json!({
            "set": prev["set"],
            "mainSocketGroup": prev["mainSocketGroup"],
            "skillNumber": prev["skillNumber"],
            "modFlag": prev["modFlag"],
        }),
    );
    engine.eval("launch.main.modes.BUILD.modFlag = true").unwrap();
    let keep = call(&engine, "set_weapon_set_quiet", json!({ "set": 2, "mainSocketGroup": null, "skillNumber": null, "modFlag": null }));
    assert_eq!(keep["changed"], true);
    assert_eq!(keep["modFlag"], true);
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(true));
    assert_eq!(engine.eval("return launch.main.modes.BUILD.mainSocketGroup").unwrap().as_u64().unwrap() as usize, idx);
    assert!(engine.eval("return launch.main.modes.BUILD.calcsTab.input.skill_number").unwrap().is_number());

    // Restore back to set 1.
    call(
        &engine,
        "set_weapon_set_quiet",
        json!({
            "set": prev["set"],
            "mainSocketGroup": prev["mainSocketGroup"],
            "skillNumber": prev["skillNumber"],
            "modFlag": prev["modFlag"],
        }),
    );
    assert_eq!(hit(), set1_hit);
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(false));

    // Invalid weapon set numbers must fail cleanly without mutating state.
    for bad in [json!(0), json!(3), json!("bad")] {
        assert!(engine.call("set_weapon_set_quiet", &json!({ "set": bad })).is_err(), "expected error for set={bad}");
    }
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn quiet_weapon_set_switch_rejects_poe1() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 quiet ws check" }));
    assert!(engine.call("set_weapon_set_quiet", &json!({ "set": 2 })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
