use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-jewels-flasks-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn item_count(engine: &Engine) -> i64 {
    engine
        .eval("local n = 0; for _ in pairs(launch.main.modes.BUILD.itemsTab.items) do n = n + 1 end; return n")
        .unwrap()
        .as_i64()
        .unwrap()
}

#[test]
fn suggest_rare_jewels_and_optimise_flasks_work_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Jewels and flasks" }));
        call(&engine, "set_level", json!({ "level": 60 }));

        // Deterministically allocate the nearest reachable jewel socket so suggest_rare_jewels has a socket to fill.
        let sock = engine
            .eval(
                r#"local spec = launch.main.modes.BUILD.spec
                local ids = {}
                for id in pairs(spec.nodes) do ids[#ids + 1] = id end
                table.sort(ids)
                local best, bestDist = nil, 999
                for _, id in ipairs(ids) do
                    local node = spec.nodes[id]
                    if node.type == "Socket" and not node.isJewelSocketExpansion and node.path and #node.path < bestDist then
                        best, bestDist = id, #node.path
                    end
                end
                if not best then error("no reachable socket found") end
                return best"#,
            )
            .unwrap()
            .as_i64()
            .unwrap();
        call(&engine, "alloc_node", json!({ "id": sock }));

        let before_items = item_count(&engine);
        let jewels = call(&engine, "suggest_rare_jewels", json!({ "preset": "balanced" }));
        let j_props = jewels["proposals"].as_array().expect("jewel proposals");
        assert!(!j_props.is_empty(), "{game}: expected rare jewel proposal: {jewels}");
        assert!(j_props[0]["raw"].as_str().is_some_and(|s| s.contains("Rarity: RARE")), "{game}: expected RARE jewel raw text");
        assert_eq!(item_count(&engine), before_items, "{game}: suggest_rare_jewels leaked items");

        let flasks = call(&engine, "optimise_flasks", json!({ "preset": "balanced" }));
        let f_props = flasks["proposals"].as_array().expect("flask proposals");
        assert!(!f_props.is_empty(), "{game}: expected flask proposals: {flasks}");
        assert!(f_props[0]["raw"].as_str().is_some_and(|s| s.contains("Rarity: MAGIC")), "{game}: expected MAGIC flask raw text");
        assert_eq!(item_count(&engine), before_items, "{game}: optimise_flasks leaked temporary items");

        // Invalid preset must fail loudly in both tools.
        assert!(engine.call("suggest_rare_jewels", &json!({ "preset": "tank" })).unwrap_err().to_string().contains("unknown aim"));
        assert!(engine.call("optimise_flasks", &json!({ "preset": "tank" })).unwrap_err().to_string().contains("unknown aim"));

        if game == "pob" {
            assert!(f_props.iter().any(|p| p["type"] == "Flask"), "PoE2 missing Flask proposal: {flasks}");
            assert!(f_props.iter().any(|p| p["type"] == "Charm"), "PoE2 missing Charm proposal: {flasks}");
        } else {
            assert!(f_props.iter().all(|p| p["type"] == "Flask"), "PoE1 should only return Flask proposals: {flasks}");
        }

        // Equipping a very strong flask must not be replaced by a strictly worse one on an uncapped build.
        let strong = if game == "pob" {
            "Rarity: Unique\nStrong Test Flask\nUltimate Life Flask\n+200 to maximum Life\n+80% to Fire Resistance\n+80% to Cold Resistance\n+80% to Lightning Resistance"
        } else {
            "Rarity: Unique\nStrong Test Flask\nDivine Life Flask\n+200 to maximum Life\n+80% to Fire Resistance\n+80% to Cold Resistance\n+80% to Lightning Resistance"
        };
        call(&engine, "equip_item_raw", json!({ "slot": "Flask 1", "text": strong }));
        call(&engine, "set_slot_active", json!({ "slot": "Flask 1", "active": true }));
        let keep_unique = call(&engine, "optimise_flasks", json!({ "slots": ["Flask 1"], "replaceUniques": false }));
        assert!(keep_unique["proposals"].as_array().unwrap().is_empty(), "{game}: unique should be kept");
        let try_replace = call(&engine, "optimise_flasks", json!({ "slots": ["Flask 1"], "replaceUniques": true }));
        assert!(try_replace["proposals"].as_array().unwrap().is_empty(), "{game}: must not replace strong flask with weaker one: {try_replace}");

        eprintln!("{game}: jewels={} flasks={} flask_ms={}", j_props.len(), f_props.len(), flasks["ms"]);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
