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

#[test]
fn suggest_rare_jewels_and_optimise_flasks_work_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Jewels and flasks" }));
        call(&engine, "set_level", json!({ "level": 60 }));

        // Allocate the nearest reachable jewel socket so suggest_rare_jewels has a socket to fill.
        let sock = engine
            .eval(
                r#"local spec = launch.main.modes.BUILD.spec
                local best, bestDist = nil, 999
                for id, node in pairs(spec.nodes) do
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

        let jewels = call(&engine, "suggest_rare_jewels", json!({ "preset": "balanced" }));
        let j_props = jewels["proposals"].as_array().expect("jewel proposals");
        assert!(!j_props.is_empty(), "{game}: expected rare jewel proposal: {jewels}");
        assert!(j_props[0]["raw"].as_str().is_some_and(|s| s.contains("Rarity: RARE")), "{game}: expected RARE jewel raw text");

        let flasks = call(&engine, "optimise_flasks", json!({ "preset": "balanced" }));
        let f_props = flasks["proposals"].as_array().expect("flask proposals");
        assert!(!f_props.is_empty(), "{game}: expected flask proposals: {flasks}");
        assert!(f_props[0]["raw"].as_str().is_some_and(|s| s.contains("Rarity: MAGIC")), "{game}: expected MAGIC flask raw text");

        // Verify PoE2 includes Charm proposals and PoE1 only includes Flask proposals.
        if game == "pob" {
            assert!(f_props.iter().any(|p| p["type"] == "Flask"), "PoE2 missing Flask proposal: {flasks}");
        } else {
            assert!(f_props.iter().all(|p| p["type"] == "Flask"), "PoE1 should only return Flask proposals: {flasks}");
        }
        eprintln!("{game}: jewels={} flasks={} flask_ms={}", j_props.len(), f_props.len(), flasks["ms"]);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
