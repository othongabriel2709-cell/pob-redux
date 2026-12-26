use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-suggest-anoint-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn suggest_anoint_ranks_notables_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Anoint test" }));
        call(&engine, "set_level", json!({ "level": 60 }));
        let res = call(&engine, "suggest_anoint", json!({ "preset": "balanced", "limit": 5 }));
        let scanned = res["scanned"].as_i64().expect("scanned count");
        assert!(scanned > 50, "{game}: expected >50 anointable notables scanned, got {scanned}");
        let list = res["suggestions"].as_array().expect("suggestions array");
        assert!(!list.is_empty(), "{game}: expected at least 1 positive anoint suggestion");
        assert!(list.len() <= 5, "{game}: limit was not respected");
        assert!(!list[0]["recipe"].as_array().unwrap().is_empty(), "{game}: missing recipe");
        assert!(list[0]["name"].is_string(), "{game}: missing notable name");

        let by_stat = call(&engine, "suggest_anoint", json!({ "stat": "Life", "limit": 3 }));
        let life_list = by_stat["suggestions"].as_array().expect("life suggestions");
        assert!(!life_list.is_empty(), "{game}: expected Life anoint suggestions");
        let first_gain = life_list[0]["gain"].as_f64().unwrap();
        assert!(first_gain > 0.0, "{game}: expected positive Life gain, got {first_gain}");

        eprintln!("{game}: scanned={scanned} ms={} top_balanced={} top_life={} (+{first_gain})", res["ms"], list[0]["name"], life_list[0]["name"]);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
