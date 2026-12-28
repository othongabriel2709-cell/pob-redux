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

fn assert_descending(list: &[Value], field: &str, ctx: &str) {
    for pair in list.windows(2) {
        let a = pair[0][field].as_f64().unwrap();
        let b = pair[1][field].as_f64().unwrap();
        assert!(a >= b, "{ctx}: expected descending {field}, got {a} before {b}");
    }
}

#[test]
fn suggest_anoint_ranks_notables_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Anoint test" }));
        call(&engine, "set_level", json!({ "level": 60 }));

        let before_tree = call(&engine, "get_tree_state", json!(null))["allocatedNodes"].clone();

        let res = call(&engine, "suggest_anoint", json!({ "preset": "balanced", "limit": 5 }));
        let scanned = res["scanned"].as_i64().expect("scanned count");
        assert!(scanned > 50, "{game}: expected >50 anointable notables scanned, got {scanned}");
        assert_eq!(res["failed"], 0, "{game}: unexpected errors: {}", res["errors"]);
        let list = res["suggestions"].as_array().expect("suggestions array");
        assert!(!list.is_empty(), "{game}: expected at least 1 positive anoint suggestion");
        assert!(list.len() <= 5, "{game}: limit was not respected");
        assert_descending(list, "score", &format!("{game} balanced"));
        assert!(!list[0]["recipe"].as_array().unwrap().is_empty(), "{game}: missing recipe");
        assert!(list[0]["name"].is_string(), "{game}: missing notable name");

        // Case-insensitive stat resolution via resolveStatKey and descending gain ordering.
        let by_stat = call(&engine, "suggest_anoint", json!({ "stat": "life", "limit": 3 }));
        assert_eq!(by_stat["stat"], "Life", "{game}: expected resolved stat key Life");
        let life_list = by_stat["suggestions"].as_array().expect("life suggestions");
        assert!(!life_list.is_empty(), "{game}: expected Life anoint suggestions");
        assert_descending(life_list, "gain", &format!("{game} life"));
        let top_life_name = life_list[0]["name"].as_str().unwrap().to_owned();
        let first_gain = life_list[0]["gain"].as_f64().unwrap();
        assert!(first_gain > 0.0, "{game}: expected positive Life gain, got {first_gain}");

        // Invalid preset and unknown stat must fail loudly.
        let bad_preset = engine.call("suggest_anoint", &json!({ "preset": "tank" })).unwrap_err().to_string();
        assert!(bad_preset.contains("unknown aim"), "{game}: unexpected preset error: {bad_preset}");
        let bad_stat = engine.call("suggest_anoint", &json!({ "stat": "NotARealStat" })).unwrap_err().to_string();
        assert!(bad_stat.contains("unknown stat"), "{game}: unexpected stat error: {bad_stat}");

        // Limit clamps cleanly to 1..=50.
        let clamped_low = call(&engine, "suggest_anoint", json!({ "preset": "balanced", "limit": 0 }));
        assert_eq!(clamped_low["suggestions"].as_array().unwrap().len(), 1, "{game}: limit 0 must clamp to 1");
        let clamped_high = call(&engine, "suggest_anoint", json!({ "preset": "balanced", "limit": 100 }));
        assert!(clamped_high["suggestions"].as_array().unwrap().len() <= 50, "{game}: limit 100 must clamp to 50");

        // FullDPS path runs cleanly without error even on a blank build.
        let full = call(&engine, "suggest_anoint", json!({ "stat": "FullDPS", "limit": 3 }));
        assert_eq!(full["stat"], "FullDPS", "{game}: expected FullDPS");

        // Tree must remain untouched (read-only).
        let after_tree = call(&engine, "get_tree_state", json!(null))["allocatedNodes"].clone();
        assert_eq!(before_tree, after_tree, "{game}: suggest_anoint must not modify allocated nodes");

        // Equip an amulet anointed with the top Life notable: it must show in currentAnoint and be excluded.
        let base = if game == "pob" { "Solar Amulet" } else { "Amber Amulet" };
        let amulet = format!("Rarity: Rare\nTest Anoint\n{base}\nImplicits: 1\n{{enchant}}Allocates {top_life_name}");
        call(&engine, "equip_item_raw", json!({ "slot": "Amulet", "text": amulet }));
        let after_anoint = call(&engine, "suggest_anoint", json!({ "stat": "Life", "limit": 50 }));
        let current = after_anoint["currentAnoint"].as_array().expect("currentAnoint");
        assert!(current.iter().any(|x| x.as_str() == Some(top_life_name.as_str())), "{game}: expected {top_life_name} in currentAnoint: {current:?}");
        let suggested = after_anoint["suggestions"].as_array().unwrap();
        assert!(!suggested.iter().any(|s| s["name"].as_str() == Some(top_life_name.as_str())), "{game}: already-anointed {top_life_name} must be excluded");

        eprintln!("{game}: scanned={scanned} ms={} top_balanced={} top_life={top_life_name} (+{first_gain})", res["ms"], list[0]["name"]);
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
