use super::*;

const NATIVE: CodexCatalogToolProfile = CodexCatalogToolProfile::NativeResponses;
const ASTRA: &str = "gpt-6.3-astra";

fn efforts(row: &Value) -> Vec<&str> {
    row["supported_reasoning_levels"]
        .as_array()
        .unwrap()
        .iter()
        .map(|level| level["effort"].as_str().unwrap())
        .collect()
}

#[test]
fn local_rows_win_but_a_missing_specific_slug_uses_the_snapshot() {
    let rows = openai_catalog::supplement(vec![
        official_gpt_row("gpt-6", "local generic"),
        official_gpt_row("gpt-6.2-sol", "local sol"),
        official_gpt_row("gpt-new", "local new"),
    ]);
    for (model, expected) in [("gpt-6.2-sol", "local sol"), ("gpt-new", "local new")] {
        assert_eq!(
            find_codex_official_model(model, &rows).unwrap()["model_messages"]
                ["instructions_template"],
            expected
        );
        assert_eq!(rows.iter().filter(|row| row["slug"] == model).count(), 1);
    }
    assert_eq!(
        find_codex_official_model(ASTRA, &rows).unwrap()["slug"],
        ASTRA
    );
    let local = openai_catalog::supplement(vec![official_gpt_row(ASTRA, "new client")]);
    assert_eq!(
        find_codex_official_model("us.openai.gpt-6.3-astra", &local).unwrap()["model_messages"]
            ["instructions_template"],
        "new client"
    );
}

#[test]
fn snapshot_preserves_instructions_and_distinguishes_provider_capabilities() {
    let rows = catalog_for(
        json!([
            {"model":ASTRA},
            {"model":"gpt-6.2-astra"},
            {"model":"other.openai.gpt-6.3-astra"},
            {"model":"gpt-6.3-astra-alias","reasoningLevels":["high","persistent"]},
        ]),
        "",
        NATIVE,
    );
    let row = &rows[0];
    let snapshot = openai_catalog::snapshot();
    let official = find_codex_official_model(ASTRA, &snapshot).unwrap();
    assert_eq!(row["model_messages"], official["model_messages"]);
    assert_eq!(
        row["base_instructions"],
        official["model_messages"]["instructions_template"]
    );
    assert_ne!(row["base_instructions"], rows[1]["base_instructions"]);
    assert_eq!(row["tool_mode"], "code_mode_only");
    assert_eq!(row["apply_patch_tool_type"], "freeform");
    assert_eq!(row["multi_agent_version"], "v2");
    assert_eq!(row["max_context_window"], 872_000);
    assert!(efforts(row).contains(&"persistent"));
    assert_eq!(row["input_modalities"], json!(["text", "image", "audio"]));
    assert_eq!(rows[2]["context_window"], 128_000);
    assert_eq!(efforts(&rows[3]), ["high", "persistent"]);
}

#[test]
fn bedrock_aliases_keep_wire_id_and_survive_round_trip() {
    for name in [
        ASTRA,
        "openai.gpt-6.3-astra",
        "us.openai.gpt-6.3-astra",
        "global.openai.gpt-6.3-astra",
    ] {
        let mut spec = json!({"model":name});
        if name == ASTRA {
            spec["bedrock"] = json!(true);
        }
        let rows = catalog_for(json!([spec]), "", NATIVE);
        let row = &rows[0];
        assert_eq!(row["slug"], name);
        assert_eq!(row["input_modalities"], json!(["text", "image"]));
        assert_eq!(row["web_search_tool_type"], "text");
        assert_eq!(row["use_responses_lite"], false);
        assert_eq!(row["service_tiers"], json!([]));
        assert_eq!(row["max_context_window"], 872_000);
        assert_eq!(row["tool_mode"], "code_mode_only");
        assert_eq!(
            efforts(row),
            ["low", "medium", "high", "xhigh", "max", "ultra"]
        );
        let catalog = json!({"models":rows});
        assert_eq!(
            build_simplified_catalog_from_texts("", &catalog.to_string()).unwrap(),
            json!({"models":[spec]})
        );
    }
}

#[test]
fn bedrock_limits_hold_for_stack_and_terminal_even_with_legacy_speed_settings() {
    let settings = json!({"modelCatalog":{"officialSpeedTiers":true,"models":[{
        "model":ASTRA,"bedrock":true,"fast":true,"lite":true,"toolMode":"direct",
        "reasoningLevels":["high","persistent"],"defaultReasoningLevel":"persistent",
        "contextWindow":350000
    }]}});
    let direct = plan_codex_model_catalog(&settings, "", NATIVE)
        .unwrap()
        .catalog
        .unwrap();
    let stack = codex_stack_third_party_rows(&CodexCatalogRow {
        settings: &settings,
        config_text: "",
        profile: NATIVE,
    })
    .unwrap();
    for row in [&direct["models"][0], &stack[0]] {
        assert_eq!(efforts(row), ["high"]);
        assert_eq!(row["default_reasoning_level"], "high");
        assert_eq!(row["tool_mode"], "direct");
        assert_eq!(row["max_context_window"], 350000);
        assert_eq!(row["auto_compact_token_limit"], 315000);
        assert_eq!(row["service_tiers"], json!([]));
        assert_eq!(row["use_responses_lite"], false);
    }
    let terminal = codex_single_model_catalog("openai.gpt-6.3-astra", "", NATIVE).unwrap();
    assert_eq!(terminal["models"][0]["use_responses_lite"], false);
    assert_eq!(terminal["models"][0]["web_search_tool_type"], "text");
}

#[test]
fn bedrock_62_retains_only_supported_tiers_and_does_not_promote_unknown_models() {
    let rows = catalog_for(
        json!([{"model":"us.openai.gpt-6.2-astra"},{"model":"openai.gpt-unknown"}]),
        "",
        NATIVE,
    );
    assert_eq!(rows[0]["service_tiers"][0]["id"], "ultrafast");
    assert!(rows[0]["default_service_tier"].is_null());
    assert_eq!(rows[1]["context_window"], 128_000);
    assert!(rows[1].get("apply_patch_tool_type").is_none());
}

/// Opt-in contract test against a real CLI. Only local catalogs, no account or inference.
#[test]
#[ignore = "requires CODEX_TEST_BIN pointing to a Codex CLI"]
fn studio_catalog_cli_roundtrip() {
    let cli = PathBuf::from(std::env::var_os("CODEX_TEST_BIN").expect("set CODEX_TEST_BIN"));
    let home = tempfile::tempdir().unwrap();
    let load = |args: &[&str]| {
        let out = codex_cli_command(&cli, args, None)
            .env("CODEX_HOME", home.path())
            .current_dir(home.path())
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["models"]
            .as_array()
            .unwrap()
            .clone()
    };
    let mut bundled = load(&["debug", "models", "--bundled"]);
    // Keep testing the fallback after a CLI upgrade includes this model.
    bundled.retain(|row| row["slug"] != ASTRA);
    let rows = openai_catalog::supplement(normalize_codex_native_rows(bundled).unwrap());
    let path = home.path().join("models.json");
    let config = format!(
        "model_catalog_json={}",
        serde_json::to_string(&path).unwrap()
    );
    let models = with_official_models(rows.to_vec(), || {
        catalog_for(
            json!([
                {"model":ASTRA}, {"model":"openai.gpt-6.3-astra"}, {"model":"us.openai.gpt-6.3-astra"}
            ]),
            "",
            NATIVE,
        )
    });
    fs::write(
        &path,
        serde_json::to_vec(&json!({"models":models})).unwrap(),
    )
    .unwrap();
    let parsed = load(&["debug", "models", "-c", &config]);
    assert_eq!(parsed.len(), models.len());
    let instructions = &find_codex_official_model(ASTRA, &rows).unwrap()["model_messages"]
        ["instructions_template"];
    for (actual, expected) in parsed.iter().zip(&models) {
        assert_eq!(
            &actual["model_messages"]["instructions_template"],
            instructions
        );
        for field in [
            "slug",
            "context_window",
            "max_context_window",
            "tool_mode",
            "multi_agent_version",
            "apply_patch_tool_type",
            "web_search_tool_type",
            "input_modalities",
            "supported_reasoning_levels",
        ] {
            assert_eq!(actual[field], expected[field], "{field}");
        }
    }
}
