use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-path-plan-ws-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

fn sorted_ids_helper() -> &'static str {
    r#"local ids = {}
    for id in pairs(spec.nodes) do ids[#ids + 1] = id end
    table.sort(ids)"#
}

#[test]
fn path_plan_respects_weapon_set_rules_in_poe2() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Path plan weapon sets" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    let sort = sorted_ids_helper();

    // Deterministically pick a reachable non-global node at distance 3..=6 and plan for weapon set 1.
    let target = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and #n.path >= 3 and #n.path <= 6 and not n.ascendancyName and not n.isCampaignReward and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant then
                    local ok, eff = pcall(function() spec.allocMode = 1; local p = spec:GetEffectiveAllocationPath(n); spec.allocMode = 0; return p end)
                    if ok and eff then return id end
                end
            end
            error("no suitable target found")"#
        ))
        .unwrap()
        .as_i64()
        .unwrap();

    let plan = call(&engine, "path_plan", json!({ "id": target, "weaponSet": 1, "max_extra": 2 }));
    assert_eq!(plan["weaponSet"], 1);
    let ids: Vec<i64> = plan["path"].as_array().unwrap().iter().map(|s| s["id"].as_i64().unwrap()).collect();
    assert!(!ids.is_empty());
    assert_eq!(*ids.last().unwrap(), target);
    for id in &ids {
        let info = engine
            .eval(&format!(
                r#"local n = launch.main.modes.BUILD.spec.nodes[{id}]
                return {{ type = n.type, socket = n.containJewelSocket == true, campaign = n.isCampaignReward == true }}"#
            ))
            .unwrap();
        assert_ne!(info["type"], "Keystone", "weapon set path must not cross unallocated keystone {id}");
        assert_ne!(info["type"], "Socket", "weapon set path must not cross unallocated socket {id}");
        assert_eq!(info["socket"], false, "weapon set path must not cross jewel socket {id}");
        assert_eq!(info["campaign"], false, "weapon set path must not cross campaign reward {id}");
    }

    // The planned route must allocate cleanly into weapon set 1.
    let state = call(&engine, "alloc_trace", json!({ "ids": ids, "weaponSet": 1 }));
    let ws1 = state["weaponSet1Nodes"].as_array().unwrap();
    assert!(ws1.iter().any(|x| x.as_i64() == Some(target)));

    // Already-allocated target matches in the same set and errors in every other set.
    let same = call(&engine, "path_plan", json!({ "id": target, "weaponSet": 1 }));
    assert_eq!(same["already_allocated"], true);
    assert_eq!(same["weaponSet"], 1);

    let err_main = engine.call("path_plan", &json!({ "id": target, "weaponSet": 0 })).unwrap_err().to_string();
    assert!(err_main.contains("already allocated in weapon set 1"), "unexpected error: {err_main}");
    let err_ws2 = engine.call("path_plan", &json!({ "id": target, "weaponSet": 2 })).unwrap_err().to_string();
    assert!(err_ws2.contains("already allocated in weapon set 1"), "unexpected error: {err_ws2}");

    // A node allocated on the main tree must error when planned for weapon set 1.
    let main_node = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and #n.path == 1 and not n.ascendancyName and not n.isCampaignReward and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant then
                    return id
                end
            end
            error("no main-tree candidate found")"#
        ))
        .unwrap()
        .as_i64()
        .unwrap();
    call(&engine, "alloc_node", json!({ "id": main_node, "weaponSet": 0 }));
    let err_from_main = engine.call("path_plan", &json!({ "id": main_node, "weaponSet": 1 })).unwrap_err().to_string();
    assert!(err_from_main.contains("already allocated in the main tree"), "unexpected error: {err_from_main}");

    // Keystones, jewel sockets, and campaign rewards must be rejected as weapon set targets.
    let keystone = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and n.type == "Keystone" then return id end
            end
            error("no keystone found")"#
        ))
        .unwrap()
        .as_i64()
        .unwrap();
    assert!(engine.call("path_plan", &json!({ "id": keystone, "weaponSet": 1 })).is_err());

    let socket = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and (n.type == "Socket" or n.containJewelSocket) then return id end
            end
            error("no jewel socket found")"#
        ))
        .unwrap()
        .as_i64()
        .unwrap();
    assert!(engine.call("path_plan", &json!({ "id": socket, "weaponSet": 1 })).is_err());

    let campaign = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and n.isCampaignReward then return id end
            end
            return nil"#
        ))
        .unwrap();
    if let Some(cid) = campaign.as_i64() {
        let err = engine.call("path_plan", &json!({ "id": cid, "weaponSet": 1 })).unwrap_err().to_string();
        assert!(err.contains("Campaign reward"), "unexpected error: {err}");
    }

    // A main-tree keystone touching a weapon set passive must also be blocked for weaponSet: 0.
    let ks_adj = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and n.type == "Keystone" then
                    for _, adj in ipairs(n.linked or {{}}) do
                        if not adj.alloc and adj.path and #adj.path == 1 and adj.type ~= "Keystone" and adj.type ~= "Socket" and not adj.containJewelSocket and not adj.ascendancyName and not adj.isCampaignReward and not adj.isMultipleChoiceVariant then
                            return {{ id, adj.id }}
                        end
                    end
                end
            end
            return nil"#
        ))
        .unwrap();
    if let Some(pair) = ks_adj.as_array() {
        let ks_id = pair[0].as_i64().unwrap();
        let adj_id = pair[1].as_i64().unwrap();
        call(&engine, "alloc_node", json!({ "id": adj_id, "weaponSet": 1 }));
        let err = engine.call("path_plan", &json!({ "id": ks_id, "weaponSet": 0 })).unwrap_err().to_string();
        assert!(err.contains("connected to weapon set passives"), "unexpected error: {err}");
    }

    // A weapon set 1 plan must never root from a node allocated in weapon set 2.
    let ws2_branch = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and #n.path == 1 and n.pathRoot and (n.pathRoot.allocMode or 0) == 0 and not n.ascendancyName and not n.isCampaignReward and not n.isMultipleChoiceVariant and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket then
                    for _, adj in ipairs(n.linked or {{}}) do
                        if not adj.alloc and adj.type ~= "Keystone" and adj.type ~= "Socket" and not adj.containJewelSocket and not adj.ascendancyName and not adj.isCampaignReward and not adj.isMultipleChoiceVariant then
                            local touches_main_or_1 = false
                            for _, k in ipairs(adj.linked or {{}}) do
                                if k.alloc and (k.allocMode == 0 or k.allocMode == 1) then touches_main_or_1 = true break end
                            end
                            if not touches_main_or_1 then return {{ id, adj.id }} end
                        end
                    end
                end
            end
            error("no isolated branch for set 2")"#
        ))
        .unwrap();
    let ws2_root = ws2_branch[0].as_i64().unwrap();
    let ws2_tip = ws2_branch[1].as_i64().unwrap();
    call(&engine, "alloc_node", json!({ "id": ws2_root, "weaponSet": 2 }));
    let np = call(&engine, "node_path", json!({ "id": ws2_tip, "weaponSet": 1 }));
    let res = engine.call("path_plan", &json!({ "id": ws2_tip, "weaponSet": 1, "max_extra": 2 }));
    match np["blocked"].as_str() {
        Some(_) => assert!(res.is_err(), "expected weapon set 1 path_plan to fail for unreachable ws2 tip {ws2_tip}: {res:?}"),
        None => {
            let plan_from_ws2 = res.unwrap_or_else(|e| panic!("expected alternate route for ws2 tip {ws2_tip}: {e}"));
            let p_ids: Vec<i64> = plan_from_ws2["path"].as_array().unwrap().iter().map(|s| s["id"].as_i64().unwrap()).collect();
            assert!(!p_ids.is_empty(), "empty path for ws2_root={ws2_root} ws2_tip={ws2_tip}: {plan_from_ws2}");
            assert!(!p_ids.contains(&ws2_root), "path_plan(weaponSet: 1) must not traverse set 2 node {ws2_root}: {p_ids:?}");
            let first_id = p_ids[0];
            let valid_root = engine
                .eval(&format!(
                    r#"local n = launch.main.modes.BUILD.spec.nodes[{first_id}]
                    for _, adj in ipairs(n.linked or {{}}) do
                        if adj.alloc and (adj.allocMode == 0 or adj.allocMode == 1) then return true end
                    end
                    return false"#
                ))
                .unwrap()
                .as_bool()
                .unwrap();
            assert!(valid_root, "path_plan(weaponSet: 1) rooted from non-main/non-set-1 node via {first_id}");
        }
    }
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn path_plan_keeps_poe1_working_and_rejects_weapon_set() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 path plan" }));
    let sort = sorted_ids_helper();
    let target = engine
        .eval(&format!(
            r#"local spec = launch.main.modes.BUILD.spec
            {sort}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and n.path and #n.path >= 2 and #n.path <= 5 and not n.ascendancyName then return id end
            end
            error("no suitable PoE1 target found")"#
        ))
        .unwrap()
        .as_i64()
        .unwrap();

    let plan = call(&engine, "path_plan", json!({ "id": target }));
    assert!(plan.get("weaponSet").is_none(), "PoE1 path_plan output must stay unchanged");
    assert!(!plan["path"].as_array().unwrap().is_empty());
    assert!(engine.call("path_plan", &json!({ "id": target, "weaponSet": 1 })).is_err());
    let _ = std::fs::remove_dir_all(user_dir);
}
