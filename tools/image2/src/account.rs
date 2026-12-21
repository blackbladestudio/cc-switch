use anyhow::{anyhow, ensure, Context, Result};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const API: &str = "https://apiconsole.blackblade.com/v1";
pub const TRIPO_API: &str = "https://apiconsole.blackblade.com/v3";

fn database(home: &Path) -> PathBuf {
    if let Some(store) = dirs::data_dir().map(|d| d.join("com.ccswitch.desktop/app_paths.json")) {
        if let Some(config) = std::fs::read(store)
            .ok()
            .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        {
            if let Some(dir) = config["app_config_dir_override"].as_str() {
                let path = dir
                    .trim()
                    .strip_prefix("~/")
                    .map(|d| home.join(d))
                    .unwrap_or_else(|| PathBuf::from(dir.trim()));
                if path.is_absolute() && path.is_dir() {
                    return path.join("cc-switch.db");
                }
            }
        }
    }
    let db = home.join(".cc-switch/cc-switch.db");
    #[cfg(windows)]
    if !db.exists() {
        if let Some(legacy) = std::env::var_os("HOME") {
            let alt = PathBuf::from(legacy).join(".cc-switch/cc-switch.db");
            if alt.is_file() {
                return alt;
            }
        }
    }
    db
}

pub fn token(home: &Path) -> Result<String> {
    let db = Connection::open_with_flags(database(home), OpenFlags::SQLITE_OPEN_READ_ONLY)
        .context("无法只读打开 CC Switch，请先同步工作室供应商")?;
    read_token(&db)
}

fn read_token(db: &Connection) -> Result<String> {
    let (config, meta): (String, String) = db.query_row(
        "SELECT settings_config, meta FROM providers WHERE app_type='codex' AND id='team-codex-blackblade-chatgpt'",
        [], |row| Ok((row.get(0)?, row.get(1)?))
    ).context("请在 CC Switch 中同步 BlackBlade 团队供应商")?;
    let meta: Value = serde_json::from_str(&meta).map_err(|_| anyhow!("团队信息无效"))?;
    let team = &meta["teamManaged"];
    ensure!(
        team["teamId"] == "blackblade"
            && team["registryEntryId"] == "blackblade-chatgpt"
            && team["removed"] == false,
        "工作室供应商未启用"
    );
    let settings: Value = serde_json::from_str(&config).map_err(|_| anyhow!("供应商配置无效"))?;
    // Never include parser diagnostics here: TOML and JSON can contain credentials.
    let cfg = settings["config"]
        .as_str()
        .and_then(|t| t.parse::<toml::Table>().ok())
        .context("无法解析团队供应商配置")?;
    let url = cfg
        .get("model_provider")
        .and_then(toml::Value::as_str)
        .and_then(|id| {
            cfg.get("model_providers")?
                .get(id)?
                .get("base_url")?
                .as_str()
        })
        .context("未找到团队网关地址")?;
    ensure!(
        matches!(
            url.trim_end_matches('/'),
            API | "http://apiconsole.blackblade.com/v1"
        ),
        "供应商地址与工作室网关不匹配"
    );
    let key = settings["auth"]["OPENAI_API_KEY"]
        .as_str()
        .unwrap_or("")
        .trim();
    ensure!(
        !key.is_empty() && key != "PROXY_MANAGED" && key.bytes().all(|c| c.is_ascii_graphic()),
        "请在 CC Switch 设置有效的工作室团队令牌"
    );
    Ok(key.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_require_the_expected_team_and_gateway() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("create table providers(app_type, id, settings_config, meta)")
            .unwrap();
        let key = "test-token";
        let mut config = serde_json::json!({"auth":{"OPENAI_API_KEY":key}});
        let mut meta = serde_json::json!({"teamManaged":{"teamId":"blackblade","registryEntryId":"blackblade-chatgpt","removed":false}});
        for (url, removed, ok) in [
            ("http://apiconsole.blackblade.com/v1", false, true),
            (API, false, true),
            ("https://apiconsole.blackblade.com.invalid/v1", false, false),
            (API, true, false),
        ] {
            meta["teamManaged"]["removed"] = Value::Bool(removed);
            config["config"] = Value::String(format!(
                "model_provider='custom'\n[model_providers.custom]\nbase_url='{url}'"
            ));
            db.execute("delete from providers", []).unwrap();
            db.execute(
                "insert into providers values ('codex','team-codex-blackblade-chatgpt',?,?)",
                [config.to_string(), meta.to_string()],
            )
            .unwrap();
            if ok {
                assert_eq!(read_token(&db).unwrap(), key)
            } else {
                assert!(!format!("{:#}", read_token(&db).unwrap_err()).contains(key))
            }
        }
    }
}
