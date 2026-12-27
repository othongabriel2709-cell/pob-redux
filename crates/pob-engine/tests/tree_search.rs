use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-tree-search-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn search_tree_finds_node_by_id_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Search by ID" }));
        let sample = engine
            .eval(
                r#"local spec = launch.main.modes.BUILD.spec
                local ids = {}
                for id in pairs(spec.nodes) do ids[#ids + 1] = id end
                table.sort(ids)
                for _, id in ipairs(ids) do
                    local n = spec.nodes[id]
                    if n.type == "Notable" and n.dn then return id end
                end
                error("no notable found")"#,
            )
            .unwrap()
            .as_i64()
            .unwrap();
        for q in [sample.to_string(), format!("#{sample}"), format!("id:{sample}")] {
            let res = call(&engine, "search_tree", json!({ "query": q }));
            let nodes = res["nodes"].as_array().unwrap();
            assert!(nodes.iter().any(|n| n["id"] == sample), "{game} query {q} missed node {sample}");
        }
        let miss = call(&engine, "search_tree", json!({ "query": "#999999999" }));
        assert!(miss["nodes"].as_array().unwrap().is_empty(), "{game} #999999999 should be empty");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
