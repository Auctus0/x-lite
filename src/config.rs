use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Config {
    pub theme: ThemeMode,
    pub page_size: usize,
    pub recent_databases: Vec<PathBuf>,
    pub read_only: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: ThemeMode::Dark,
            page_size: 200,
            recent_databases: Vec::new(),
            read_only: false,
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let Some(path) = config_path() else {
            return Self::default();
        };

        match std::fs::read_to_string(&path) {
            Ok(content) => serde_json::from_str(&content).unwrap_or_else(|error| {
                log::warn!("config parse failed: {error}");
                Self::default()
            }),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                log::warn!("config read failed: {error}");
                Self::default()
            }
        }
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };

        if let Some(parent) = path.parent() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                log::warn!("config directory failed: {error}");
                return;
            }
        }

        let temporary = path.with_extension("json.tmp");
        match serde_json::to_vec_pretty(self) {
            Ok(content) => {
                if let Err(error) = std::fs::write(&temporary, content) {
                    log::warn!("config write failed: {error}");
                    return;
                }

                if let Err(error) = std::fs::rename(&temporary, &path) {
                    log::warn!("config replace failed: {error}");
                }
            }
            Err(error) => log::warn!("config serialize failed: {error}"),
        }
    }

    pub fn remember(&mut self, path: &Path) {
        self.recent_databases.retain(|item| item != path);
        self.recent_databases.insert(0, path.to_path_buf());
        self.recent_databases.truncate(8);
    }

    pub fn forget(&mut self, path: &Path) {
        self.recent_databases.retain(|item| item != path);
    }
}

fn config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "Auctus0", "X-Lite")
        .map(|directories| directories.config_dir().join("config.json"))
}
