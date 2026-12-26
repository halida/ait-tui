use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::client::protocol::{ModelInfo, ProviderInfo};

pub const MODEL_CATALOG_CACHE_VERSION: u32 = 1;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelCatalogCache {
    pub version: u32,
    pub providers: Vec<ProviderInfo>,
    pub models: HashMap<String, Vec<ModelInfo>>,
}

pub fn default_model_catalog_cache_path() -> Option<PathBuf> {
    dirs::config_dir().map(|dir| dir.join("ait-tui").join("model-catalog-cache.json"))
}

pub fn load_model_catalog_cache(path: &Path) -> Option<ModelCatalogCache> {
    let text = fs::read_to_string(path).ok()?;
    let cache: ModelCatalogCache = serde_json::from_str(&text).ok()?;
    if cache.version != MODEL_CATALOG_CACHE_VERSION {
        return None;
    }
    Some(cache)
}

/// Write `cache` via `tmp + rename` in the same directory so an interrupted
/// save cannot truncate the existing file.
pub fn save_model_catalog_cache_atomic(path: &Path, cache: &ModelCatalogCache) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("model-catalog-cache.json");
    let tmp_path = path.with_file_name(format!(
        "{file_name}.tmp.{}.{}",
        std::process::id(),
        uuid::Uuid::new_v4()
    ));
    let text = serde_json::to_string_pretty(cache)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    let write_result = (|| -> io::Result<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp_path)?;
        file.write_all(text.as_bytes())?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp_path, path)?;
        Ok(())
    })();
    if write_result.is_err() {
        let _ = fs::remove_file(&tmp_path);
    }
    write_result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::protocol::SelectOption;

    fn temp_cache_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ait-tui-model-catalog-{name}-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        dir.join("model-catalog-cache.json")
    }

    #[test]
    fn saves_and_loads_roundtrip_without_leaving_tmp_files() {
        let path = temp_cache_path("roundtrip");
        let dir = path.parent().unwrap();
        let mut models = HashMap::new();
        models.insert(
            "antigravity".to_owned(),
            vec![ModelInfo {
                id: "gemini-4-neon".to_owned(),
                label: "Gemini 4 Neon".to_owned(),
                thinking_options: vec![SelectOption {
                    id: "high".to_owned(),
                    label: "High".to_owned(),
                }],
                default_thinking_option_id: Some("high".to_owned()),
            }],
        );
        let cache = ModelCatalogCache {
            version: MODEL_CATALOG_CACHE_VERSION,
            providers: vec![ProviderInfo {
                provider: "antigravity".to_owned(),
                available: true,
                error: None,
            }],
            models,
        };
        save_model_catalog_cache_atomic(&path, &cache).expect("save cache");
        let entries: Vec<_> = fs::read_dir(dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(entries, vec!["model-catalog-cache.json".to_owned()]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).expect("metadata").permissions().mode() & 0o777;
            assert_eq!(mode, 0o600, "model catalog cache should be 0600");
        }

        let loaded = load_model_catalog_cache(&path).expect("load cache");
        assert_eq!(loaded.version, MODEL_CATALOG_CACHE_VERSION);
        assert_eq!(loaded.providers.len(), 1);
        assert_eq!(loaded.providers[0].provider, "antigravity");
        assert!(loaded.providers[0].available);
        assert_eq!(loaded.models["antigravity"].len(), 1);
        assert_eq!(loaded.models["antigravity"][0].id, "gemini-4-neon");
        assert_eq!(
            loaded.models["antigravity"][0]
                .default_thinking_option_id
                .as_deref(),
            Some("high")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_corrupt_or_mismatched_version_returns_none() {
        let missing = temp_cache_path("missing");
        assert!(load_model_catalog_cache(&missing).is_none());

        let corrupt = temp_cache_path("corrupt");
        let dir = corrupt.parent().unwrap();
        fs::create_dir_all(dir).expect("mkdir");
        fs::write(&corrupt, "{ not json").expect("write corrupt");
        assert!(load_model_catalog_cache(&corrupt).is_none());

        fs::write(&corrupt, r#"{"version": 999, "providers": [], "models": {}}"#)
            .expect("write bad version");
        assert!(load_model_catalog_cache(&corrupt).is_none());

        let _ = fs::remove_dir_all(dir);
    }
}
