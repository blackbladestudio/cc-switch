//! Third-party GPT metadata only. Never expand an authenticated account's list.
use super::normalize_codex_native_rows;
use serde_json::{json, Value};
use std::sync::{Arc, LazyLock};

static SNAPSHOT: LazyLock<Arc<[Value]>> = LazyLock::new(|| {
    #[derive(serde::Deserialize)]
    struct Catalog {
        models: Vec<Value>,
    }
    let catalog: Catalog =
        serde_json::from_str(include_str!("../resources/openai-codex/models.json"))
            .expect("invalid bundled OpenAI catalog");
    normalize_codex_native_rows(catalog.models)
        .expect("invalid OpenAI model metadata")
        .into()
});

pub(super) fn snapshot() -> Arc<[Value]> {
    Arc::clone(&SNAPSHOT)
}

/// Keep local definitions intact, including newly released or revised models.
/// Add only missing slugs so longest-prefix lookup can still find a more specific row.
pub(super) fn supplement(mut local: Vec<Value>) -> Arc<[Value]> {
    let local_count = local.len();
    for row in SNAPSHOT.iter() {
        if !local[..local_count]
            .iter()
            .any(|candidate| candidate["slug"] == row["slug"])
        {
            local.push(row.clone());
        }
    }
    local.into()
}

/// Only strip recognized Bedrock prefixes for metadata lookup. The wire ID stays intact.
pub(super) fn bedrock_slug(model: &str) -> Option<&str> {
    ["openai.", "us.openai.", "global.openai."]
        .iter()
        .find_map(|prefix| model.strip_prefix(prefix))
        .filter(|slug| slug.starts_with("gpt-") && !slug.contains('/'))
}

/// Apply the Bedrock constraints after per-model overrides, including legacy Fast/Lite.
pub(super) fn apply_bedrock(entry: &mut Value) {
    if let Some(levels) = entry["supported_reasoning_levels"].as_array_mut() {
        levels.retain(|level| level["effort"] != "persistent");
    }
    if entry["default_reasoning_level"] == "persistent" {
        entry["default_reasoning_level"] = Value::Null;
    }
    if let Some(modalities) = entry["input_modalities"].as_array_mut() {
        modalities.retain(|mode| mode != "audio");
    }
    entry["web_search_tool_type"] = json!("text");
    entry["use_responses_lite"] = json!(false);
    entry["additional_speed_tiers"] = json!([]);
    entry["default_service_tier"] = Value::Null;
    // A gateway using short IDs may strip service_tier. Never opt in to a paid
    // tier, and do not expose OpenAI priority as a Bedrock tier.
    entry["service_tiers"] = match entry["slug"].as_str().and_then(bedrock_slug) {
        Some("gpt-6-astra" | "gpt-6.1-sol" | "gpt-6.2-astra") => {
            json!([{"id":"ultrafast","name":"Ultrafast","description":"The fastest available responses for latency-sensitive work."}])
        }
        _ => json!([]),
    };
}
