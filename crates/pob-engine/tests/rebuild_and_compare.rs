use std::path::PathBuf;

use pob_engine::pool::{EnginePool, RebuildOptions, rebuild_tree};
use pob_engine::{EngineConfig, EngineHandle};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(EngineHandle, EnginePool, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-rebuild-{game}-{}", std::process::id()));
    let cfg = EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None };
    let engine = EngineHandle::spawn(cfg.clone());
    engine.wait_ready().expect("boot");
    let pool = EnginePool::new(cfg, 2);
    Some((engine, pool, user_dir))
}

fn call(engine: &EngineHandle, method: &str, params: Value) -> Value {
    engine.call(method, params).unwrap_or_else(|e| panic!("{method}: {e}")).result
}

#[test]
fn rebuild_and_compare_poe2_is_read_only_and_applies_as_new_spec() {
    let Some((engine, pool, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Rebuild PoE2 test" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 30 to 60 Physical Damage" }));

    let g1 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g1, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": g1 }));

    let g2 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g2, "nameSpec": "Fireball" }));

    // Allocate 8 reachable nodes deterministically on main tree.
    engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids = {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            local picked = 0
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and #n.path == 1 and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
                then
                    spec:AllocNode(n)
                    spec:BuildAllDependsAndPaths()
                    picked = picked + 1
                    if picked == 8 then break end
                end
            end
            return picked"#,
        )
        .unwrap();
    engine.call("refresh", Value::Null).unwrap();
    engine.eval("launch.main.modes.BUILD.modFlag = false").unwrap();

    // Invalid budgets fail loudly on prepare_rebuild.
    for bad in [json!(0), json!(-3), json!("abc"), json!(2.5)] {
        assert!(engine.call("prepare_rebuild", json!({ "budget": bad })).is_err(), "expected error for budget {bad}");
    }

    let before_tree = call(&engine, "get_tree_state", Value::Null);
    let budget = before_tree["passivePointsSpent"].as_u64().unwrap() as u32;
    assert!(budget >= 1);

    let res = rebuild_tree(
        &engine,
        &pool,
        RebuildOptions {
            stat: "CombinedDPS".into(),
            budget: Some(budget),
            keep_keystones: true,
            keep_jewels: true,
            with_weapon_swap: true,
        },
    )
    .expect("rebuild_tree");

    // Main engine must remain completely untouched.
    let after_ro = call(&engine, "get_tree_state", Value::Null);
    assert_eq!(before_tree["allocatedNodes"], after_ro["allocatedNodes"], "rebuild_tree must be read-only");
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(false), "must not dirty modFlag");

    assert!(res["pointsAfter"].as_u64().unwrap() <= budget as u64, "rebuilt points must fit budget: {res}");
    assert_eq!(
        res["refundCount"].as_u64().unwrap() as usize,
        res["nodesRemoved"].as_array().unwrap().len(),
        "refundCount must match nodesRemoved length"
    );
    assert!(res["delta"].is_object(), "expected stats delta object");
    assert!(res["weaponSwap"].is_object(), "expected weaponSwap analysis on PoE2 with_weapon_swap=true");

    // Checkpoint + apply as a new spec must preserve the original spec tab.
    let specs_before = call(&engine, "list_specs", Value::Null)["specs"].as_array().unwrap().len();
    let ckpt = call(&engine, "checkpoint", json!({ "label": "before-rebuild" }));
    assert_eq!(ckpt["label"], "before-rebuild");
    call(&engine, "apply_rebuild", json!({ "mode": "new_spec", "title": "Rebuilt Test", "finalNodes": res["finalNodes"] }));
    let specs_after = call(&engine, "list_specs", Value::Null)["specs"].as_array().unwrap().len();
    assert_eq!(specs_after, specs_before + 1, "expected new_spec to add one spec tab");

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn rebuild_and_compare_works_in_poe1() {
    let Some((engine, pool, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "Rebuild PoE1 test" }));
    call(&engine, "set_level", json!({ "level": 50 }));
    let g1 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g1, "nameSpec": "Fireball" }));
    call(&engine, "set_main_skill", json!({ "index": g1 }));
    engine.call("refresh", Value::Null).unwrap();

    let res = rebuild_tree(
        &engine,
        &pool,
        RebuildOptions {
            stat: "CombinedDPS".into(),
            budget: Some(6),
            keep_keystones: true,
            keep_jewels: true,
            with_weapon_swap: false,
        },
    )
    .expect("poe1 rebuild_tree");
    assert!(res["pointsAfter"].as_u64().unwrap() <= 6);
    assert!(res["weaponSwap"].is_null());
    assert!(res["delta"].is_object());

    let _ = std::fs::remove_dir_all(user_dir);
}
