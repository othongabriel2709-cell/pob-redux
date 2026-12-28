use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-gear-headroom-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn optimise_gear_reports_headroom_and_honors_focus_in_both_games() {
    for game in ["pob", "pob1"] {
        let Some((engine, user_dir)) = boot(game) else { continue };
        call(&engine, "new_build", json!({ "name": "Headroom check" }));
        call(&engine, "set_level", json!({ "level": 60 }));

        // Non-headline stat (LifeRegen) must resolve and appear in after/output, and unknown stats must fail loudly.
        let res = call(
            &engine,
            "optimise_gear",
            json!({ "slots": ["Ring 1"], "resist": 75, "chaos": 20, "focus": ["life_regen", "ChaosResist"], "requireMods": ["life"] }),
        );
        let h = res.get("headroom").expect("headroom missing");
        let after = &res["after"];
        assert!(after.get("LifeRegen").is_some(), "{game}: non-headline focus stat LifeRegen missing from after: {after}");
        let fire_expected = after["FireResist"].as_f64().unwrap_or(0.0) - 75.0;
        let chaos_expected = after["ChaosResist"].as_f64().unwrap_or(0.0) - 20.0;
        let str_expected = after["Str"].as_f64().unwrap_or(0.0) - after["ReqStr"].as_f64().unwrap_or(0.0);
        assert!((h["fireResistMargin"].as_f64().unwrap() - fire_expected).abs() < 1e-6);
        assert!((h["chaosResistMargin"].as_f64().unwrap() - chaos_expected).abs() < 1e-6);
        assert!((h["strMargin"].as_f64().unwrap() - str_expected).abs() < 1e-6);
        if game == "pob" {
            assert!(h["spiritUnreserved"].is_number(), "PoE2 headroom should include spiritUnreserved");
        } else {
            assert!(h.get("spiritUnreserved").is_none(), "PoE1 headroom must not include spiritUnreserved");
        }
        assert!(!res["proposals"].as_array().unwrap().is_empty(), "{game}: expected Ring 1 proposal");

        let bad = engine
            .call("optimise_gear", &json!({ "slots": ["Ring 1"], "focus": ["NotARealStat"] }))
            .unwrap_err()
            .to_string();
        assert!(bad.contains("unknown focus stat"), "{game}: unexpected focus error: {bad}");
        let _ = std::fs::remove_dir_all(user_dir);
    }
}
