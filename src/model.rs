use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Sound {
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub image: Option<PathBuf>,
    pub hotkey: Option<String>,
    /// Cached loudness gain (see `loudness::gain_for`); None until analyzed.
    #[serde(default)]
    pub gain: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub sounds: Vec<Sound>,
    pub output_device: Option<String>,
    pub volume: f32,
    #[serde(default)]
    pub watched_folders: Vec<PathBuf>,
    /// Global hotkey for "Stop all" (same format as `Sound::hotkey`).
    #[serde(default)]
    pub stop_hotkey: Option<String>,
    /// Play every sound at an even loudness using each sound's cached gain.
    #[serde(default)]
    pub normalize: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self { sounds: vec![], output_device: None, volume: 0.8, watched_folders: vec![], stop_hotkey: None, normalize: false }
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("echopad").join("config.json")
}

impl Config {
    pub fn load_from(path: &PathBuf) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_to(&self, path: &PathBuf) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)
    }

    pub fn load() -> Self {
        Self::load_from(&config_path())
    }

    pub fn save(&self) {
        if let Err(e) = self.save_to(&config_path()) {
            eprintln!("failed to save config: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("echopad-test-{}", uuid::Uuid::new_v4()));
        let path = dir.join("config.json");
        let cfg = Config {
            sounds: vec![Sound {
                id: "1".into(),
                path: "a.mp3".into(),
                name: "a".into(),
                image: Some("a.png".into()),
                hotkey: Some("ctrl+shift+KeyA".into()),
                gain: Some(0.5),
            }],
            output_device: Some("Speakers".into()),
            volume: 0.5,
            watched_folders: vec!["music".into()],
            stop_hotkey: Some("ctrl+alt+S".into()),
            normalize: true,
        };
        cfg.save_to(&path).unwrap();
        let back = Config::load_from(&path);
        assert_eq!(back.sounds, cfg.sounds);
        assert_eq!(back.output_device, cfg.output_device);
        assert_eq!(back.stop_hotkey, cfg.stop_hotkey);
        assert_eq!(back.watched_folders, cfg.watched_folders);
        assert!(back.normalize);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn old_config_without_watched_folders_loads() {
        let dir = std::env::temp_dir().join(format!("echopad-old-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.json");
        std::fs::write(&path, r#"{"sounds":[],"output_device":null,"volume":0.3}"#).unwrap();
        let cfg = Config::load_from(&path);
        assert!(cfg.watched_folders.is_empty());
        assert_eq!(cfg.stop_hotkey, None);
        assert_eq!(cfg.volume, 0.3);
        assert!(!cfg.normalize);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn missing_file_gives_default() {
        let cfg = Config::load_from(&PathBuf::from("/nonexistent/x.json"));
        assert!(cfg.sounds.is_empty());
    }
}
