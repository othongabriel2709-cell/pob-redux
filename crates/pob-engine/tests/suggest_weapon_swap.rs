use std::path::PathBuf;

use pob_engine::{Engine, EngineConfig};
use serde_json::{Value, json};

fn boot(game: &str) -> Option<(Engine, PathBuf)> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources").join(game);
    if !root.join("Launch.lua").is_file() {
        eprintln!("skipping {game}: no PoB data (run pob-sync)");
        return None;
    }
    let user_dir = std::env::temp_dir().join(format!("pob-engine-suggest-ws-{game}-{}", std::process::id()));
    let engine = Engine::boot(EngineConfig { pob_root: root, user_dir: user_dir.clone(), cache_dir: None, data_dir: None }).expect("boot");
    Some((engine, user_dir))
}

fn call(engine: &Engine, method: &str, params: Value) -> Value {
    engine.call(method, &params).unwrap_or_else(|e| panic!("{method}: {e}"))
}

#[test]
fn suggest_weapon_swap_finds_pairs_and_executes_cleanly_in_poe2() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Weapon swap test" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 30 to 60 Physical Damage" }));

    // Main skill (attack) + secondary active skill (spell) usable in Set 2.
    let g1 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g1, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": g1 }));

    let g2 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g2, "nameSpec": "Fireball" }));

    // Deterministically allocate one melee/attack node and one spell node reachable from Warrior start.
    let allocated_ids: Vec<i64> = engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids = {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            local picked = {}
            local function matchLine(n, pat)
                for _, l in ipairs(n.sd or {}) do
                    local low = l:lower()
                    if low:find(pat, 1, true) and not low:find(" if ", 1, true) and not low:find("recently", 1, true) then return true end
                end
                return false
            end
            local function okNode(n)
                return not n.alloc and n.path and #n.path <= 14 and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
            end
            local function allocKind(pats)
                for _, pat in ipairs(pats) do
                    for _, id in ipairs(ids) do
                        local n = spec.nodes[id]
                        if okNode(n) and matchLine(n, pat) then
                            local safe = true
                            for _, pn in ipairs(n.path) do
                                if pn.type == "Keystone" or pn.type == "Socket" or pn.containJewelSocket or pn.isCampaignReward or pn.ascendancyName then
                                    safe = false break
                                end
                            end
                            if safe then
                                spec:AllocNode(n)
                                spec:BuildAllDependsAndPaths()
                                picked[#picked + 1] = id
                                return
                            end
                        end
                    end
                end
                error("no reachable node matching " .. table.concat(pats, ", "))
            end
            allocKind({ "melee damage", "physical damage", "attack damage" })
            allocKind({ "spell damage", "cast speed" })
            return picked"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(allocated_ids.len(), 2, "expected both melee and spell nodes allocated");
    // Ensure fresh calculation after direct spec allocation in test setup.
    engine.call("refresh", &Value::Null).unwrap();
    engine.eval("launch.main.modes.BUILD.modFlag = false").unwrap();

    // sanity_check should hint at unused weapon set passive points.
    let sanity = call(&engine, "sanity_check", Value::Null);
    let hint = sanity["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "tree.weapon-set-unused");
    assert!(hint.is_some(), "expected tree.weapon-set-unused hint in sanity_check: {sanity}");
    assert_eq!(hint.unwrap()["severity"], "low");

    let before_tree = call(&engine, "get_tree_state", Value::Null);
    let res = call(&engine, "suggest_weapon_swap", json!({ "keepDefences": true, "allowTradeoff": false, "limit": 8 }));
    let after_ro_tree = call(&engine, "get_tree_state", Value::Null);
    assert_eq!(before_tree["allocatedNodes"], after_ro_tree["allocatedNodes"], "suggest_weapon_swap must be read-only");
    assert_eq!(before_tree["weaponSet1Nodes"], after_ro_tree["weaponSet1Nodes"]);
    assert_eq!(before_tree["weaponSet2Nodes"], after_ro_tree["weaponSet2Nodes"]);
    assert_eq!(engine.eval("return launch.main.modes.BUILD.modFlag").unwrap(), Value::Bool(false), "must not dirty modFlag");
    assert_eq!(res["set2Group"]["index"], g2);
    let freed = res["pointsFreed"].as_i64().unwrap();
    assert!(freed >= 1, "expected at least 1 freed point from melee/spell pair: {res}");
    assert_eq!(freed, res["pointsBefore"].as_i64().unwrap() - res["pointsAfter"].as_i64().unwrap());

    // Confirm no forbidden node types are suggested.
    for key in ["moveToSet1", "moveToSet2"] {
        for row in res[key].as_array().unwrap() {
            let id = row["id"].as_i64().unwrap();
            let info = engine
                .eval(&format!(
                    r#"local n = launch.main.modes.BUILD.spec.nodes[{id}]
                    return {{ type = n.type, socket = n.containJewelSocket == true, campaign = n.isCampaignReward == true, asc = n.ascendancyName ~= nil }}"#
                ))
                .unwrap();
            assert_ne!(info["type"], "Keystone");
            assert_ne!(info["type"], "Socket");
            assert_eq!(info["socket"], false);
            assert_eq!(info["campaign"], false);
            assert_eq!(info["asc"], false);
        }
    }

    // Actually execute the returned full `steps` plan (already includes freeSlots moves) and verify passivePointsSpent drops by exactly pointsFreed.
    let spent_before = before_tree["passivePointsSpent"].as_i64().unwrap();
    for step in res["steps"].as_array().unwrap() {
        let action = step["action"].as_str().unwrap();
        let id = step["id"].as_i64().unwrap();
        match action {
            "dealloc" => call(&engine, "dealloc_node", json!({ "id": id })),
            "alloc" => call(&engine, "alloc_node", json!({ "id": id, "weaponSet": step["weaponSet"].as_i64().unwrap() })),
            other => panic!("unexpected step action: {other}"),
        };
    }
    let final_tree = call(&engine, "get_tree_state", Value::Null);
    let spent_after = final_tree["passivePointsSpent"].as_i64().unwrap();
    assert_eq!(spent_before - spent_after, freed, "expected passivePointsSpent {spent_before} -> {} (got {spent_after})", spent_before - freed);

    // v2: nodeComparison must include recommended set1 / set2 / both entries.
    let comp = res["nodeComparison"].as_array().unwrap();
    assert!(!comp.is_empty(), "expected non-empty nodeComparison: {res}");
    for row in comp {
        let rec = row["recommended"].as_str().unwrap();
        assert!(["set1", "set2", "both"].contains(&rec), "unexpected recommended value: {rec}");
    }

    // Level 1 with 0 weapon set points available stays silent in sanity_check and reports 0 freed.
    call(&engine, "new_build", json!({ "name": "Level 1 check" }));
    call(&engine, "set_level", json!({ "level": 1 }));
    let early_g = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": early_g, "nameSpec": "Fireball" }));
    let early_avail = call(&engine, "get_tree_state", Value::Null)["weaponSetPointsAvailablePerSet"].as_i64().unwrap_or(0);
    if early_avail == 0 {
        let early_sanity = call(&engine, "sanity_check", Value::Null);
        assert!(
            !early_sanity["findings"].as_array().unwrap().iter().any(|f| f["id"] == "tree.weapon-set-unused"),
            "level 1 with 0 weapon set points must not warn: {early_sanity}"
        );
        let early_swap = call(&engine, "suggest_weapon_swap", Value::Null);
        assert_eq!(early_swap["pointsFreed"], 0);
    }

    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn suggest_weapon_swap_v2_uses_asymmetric_free_slots_and_reports_prepare() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Asymmetric weapon swap test" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 30 to 60 Physical Damage" }));

    let g1 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g1, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": g1 }));

    let g2 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g2, "nameSpec": "Fireball" }));

    // First alloc a main-tree path to a melee/physical damage node.
    let setup: Value = engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids = {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            local function safe(n)
                return not n.alloc and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
            end
            local function matchLine(n, pat)
                for _, l in ipairs(n.sd or {}) do
                    local low = l:lower()
                    if low:find(pat, 1, true) and not low:find(" if ", 1, true) and not low:find("recently", 1, true) then return true end
                end
                return false
            end
            local foundMelee = false
            for _, pat in ipairs({ "melee damage", "physical damage", "attack damage" }) do
                for _, id in ipairs(ids) do
                    local n = spec.nodes[id]
                    if safe(n) and n.path and #n.path <= 10 and matchLine(n, pat) then
                        local ok = true
                        for _, pn in ipairs(n.path) do
                            if pn.type == "Keystone" or pn.type == "Socket" or pn.containJewelSocket or pn.isCampaignReward or pn.ascendancyName then
                                ok = false break
                            end
                        end
                        if ok then
                            spec:AllocNode(n)
                            spec:BuildAllDependsAndPaths()
                            foundMelee = true
                            break
                        end
                    end
                end
                if foundMelee then break end
            end
            return { foundMelee = foundMelee }"#,
        )
        .unwrap();
    assert_eq!(setup["foundMelee"], true);

    // Then pick 2 still-unallocated 1-step nodes and allocate them on Set 2 (ws1 = 0, ws2 = 2 -> 2 free lagging slots on Set 1!).
    let ws2_ids: Vec<i64> = engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids = {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            local out = {}
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
                    and n.path and #n.path == 1
                then
                    out[#out + 1] = id
                    if #out == 2 then break end
                end
            end
            return out"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(ws2_ids.len(), 2);
    for id in ws2_ids {
        call(&engine, "alloc_node", json!({ "id": id, "weaponSet": 2 }));
    }
    engine.call("refresh", &Value::Null).unwrap();
    engine.eval("launch.main.modes.BUILD.modFlag = false").unwrap();

    let res = call(&engine, "suggest_weapon_swap", json!({ "keepDefences": true, "allowTradeoff": false, "limit": 8 }));
    assert_eq!(res["freeSlotsAvailable"]["set1"], 2, "expected 2 free lagging slots on Set 1: {res}");
    assert_eq!(res["freeSlotsAvailable"]["set2"], 0);
    let free_set1 = res["freeSlots"]["set1"].as_array().unwrap();
    assert!(!free_set1.is_empty(), "expected freeSlots.set1 to suggest moves or 0-cost allocs: {res}");
    let prep = res["prepareMoves"].as_array().unwrap();
    assert!(!prep.is_empty(), "expected single-sided prepareMoves: {res}");
    for w in prep.windows(2) {
        let g0 = w[0]["gainForSet"].as_f64().unwrap();
        let g1 = w[1]["gainForSet"].as_f64().unwrap();
        assert!(g0 >= g1 - 1e-9, "prepareMoves must be sorted by gainForSet desc: {g0} < {g1}");
    }
    assert!(
        res["pointsFreed"].as_i64().unwrap() >= 1 || free_set1.iter().any(|r| r["kind"] == "alloc" && r["pointsCost"] == 0),
        "expected either immediate freed point or 0-cost free alloc: {res}"
    );

    // Execute the full `steps` plan (already includes free-slot moves) and confirm exact point budget change.
    let before_spent = call(&engine, "get_tree_state", Value::Null)["passivePointsSpent"].as_i64().unwrap();
    for step in res["steps"].as_array().unwrap() {
        let action = step["action"].as_str().unwrap();
        let id = step["id"].as_i64().unwrap();
        match action {
            "dealloc" => call(&engine, "dealloc_node", json!({ "id": id })),
            "alloc" => call(&engine, "alloc_node", json!({ "id": id, "weaponSet": step["weaponSet"].as_i64().unwrap() })),
            other => panic!("unexpected step action: {other}"),
        };
    }
    let after_spent = call(&engine, "get_tree_state", Value::Null)["passivePointsSpent"].as_i64().unwrap();
    assert_eq!(before_spent - after_spent, res["pointsFreed"].as_i64().unwrap());
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn suggest_weapon_swap_v2_handles_full_set_and_reports_blocks() {
    let Some((engine, user_dir)) = boot("pob") else { return };
    call(&engine, "new_build", json!({ "name": "Full set + blocks test" }));
    call(&engine, "set_level", json!({ "level": 60 }));
    call(&engine, "equip_item_raw", json!({ "slot": "Weapon 1", "text": "Rarity: Rare\nTest Mace\nWooden Club\nImplicits: 0\nAdds 30 to 60 Physical Damage" }));

    let g1 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g1, "nameSpec": "Boneshatter" }));
    call(&engine, "set_main_skill", json!({ "index": g1 }));

    let g2 = call(&engine, "add_socket_group", json!({}))["groupIndex"].as_u64().unwrap();
    call(&engine, "add_gem", json!({ "groupIndex": g2, "nameSpec": "Fireball" }));

    // Allocate a melee node on main tree, then 2 nodes on Set 2 and cap maxWeaponSets=2
    // so Set 2 is completely full (spare2 == 0) while Set 1 still has 2 free lagging slots.
    engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids = {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            local function safe(n)
                return not n.alloc and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
            end
            local function has(n, pat)
                for _, l in ipairs(n.sd or {}) do
                    local low = l:lower()
                    if low:find(pat, 1, true) and not low:find(" if ", 1, true) and not low:find("recently", 1, true) then return true end
                end
                return false
            end
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if safe(n) and n.path and #n.path <= 12 and has(n, "melee damage") then
                    local ok = true
                    for _, pn in ipairs(n.path) do
                        if pn.type == "Keystone" or pn.type == "Socket" or pn.containJewelSocket or pn.isCampaignReward or pn.ascendancyName then
                            ok = false break
                        end
                    end
                    if ok then spec:AllocNode(n); spec:BuildAllDependsAndPaths(); break end
                end
            end"#,
        )
        .unwrap();
    let ws2_ids: Vec<i64> = engine
        .eval(
            r#"local spec = launch.main.modes.BUILD.spec
            local ids, out = {}, {}
            for id in pairs(spec.nodes) do ids[#ids + 1] = id end
            table.sort(ids)
            for _, id in ipairs(ids) do
                local n = spec.nodes[id]
                if not n.alloc and not n.ascendancyName and not n.isCampaignReward
                    and n.type ~= "Keystone" and n.type ~= "Socket" and not n.containJewelSocket and not n.isMultipleChoiceVariant
                    and n.path and #n.path == 1
                then
                    out[#out + 1] = id
                    if #out == 2 then break end
                end
            end
            return out"#,
        )
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    for id in ws2_ids {
        call(&engine, "alloc_node", json!({ "id": id, "weaponSet": 2 }));
    }
    engine.eval("launch.main.modes.BUILD.maxWeaponSets = 2").unwrap();
    engine.call("refresh", &Value::Null).unwrap();
    let res = call(&engine, "suggest_weapon_swap", json!({ "keepDefences": true, "allowTradeoff": false, "limit": 8 }));
    assert_eq!(res["weaponSetPointsUsed"]["set2"], 2, "expected Set 2 full: {res}");
    assert_eq!(res["freeSlotsAvailable"]["set1"], 2, "expected 2 free slots on Set 1 even when Set 2 is full: {res}");
    assert_eq!(res["freeSlotsAvailable"]["set2"], 0);
    assert!(
        res["blockedByDefences"]["count"].is_u64() && res["blockedByTradeoff"]["count"].is_u64(),
        "expected structured block counters: {res}"
    );
    assert_ne!(
        res["reason"].as_str().unwrap_or(""),
        "weapon set passive points are already fully used",
        "must not bail out when only one set is full: {res}"
    );
    // sanity_check must also warn when only one set is full and the other has free points.
    let sanity = call(&engine, "sanity_check", Value::Null);
    assert!(
        sanity["findings"].as_array().unwrap().iter().any(|f| f["id"] == "tree.weapon-set-unused"),
        "expected tree.weapon-set-unused when only one set is full: {sanity}"
    );
    // Invalid set2Group values must fail loudly instead of silently falling back to auto-detect.
    for bad in [json!("abc"), json!(0), json!(-1), json!(2.5)] {
        assert!(
            engine.call("suggest_weapon_swap", &json!({ "set2Group": bad })).is_err(),
            "expected error for invalid set2Group: {bad}"
        );
    }
    let _ = std::fs::remove_dir_all(user_dir);
}

#[test]
fn suggest_weapon_swap_rejects_poe1_and_stays_silent_in_sanity_check() {
    let Some((engine, user_dir)) = boot("pob1") else { return };
    call(&engine, "new_build", json!({ "name": "PoE1 weapon swap check" }));
    assert!(engine.call("suggest_weapon_swap", &Value::Null).is_err());
    let sanity = call(&engine, "sanity_check", Value::Null);
    assert!(
        !sanity["findings"].as_array().unwrap().iter().any(|f| f["id"] == "tree.weapon-set-unused"),
        "PoE1 sanity_check must never emit tree.weapon-set-unused"
    );
    let _ = std::fs::remove_dir_all(user_dir);
}
