use crate::engine::MODELS;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    pub fn dark(self, system: bool) -> bool {
        match self {
            Self::System => system,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub model: usize,
    pub voice: usize,
    pub speed: u16,
    pub hud: bool,
    pub guide_dismissed: bool,
    pub auto_updates: bool,
    pub clean: bool,
    pub appearance: Appearance,
    pub font_size: u8,
    pub local: Option<PathBuf>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            model: 0,
            voice: 0,
            speed: 100,
            hud: true,
            guide_dismissed: false,
            auto_updates: false,
            clean: false,
            appearance: Appearance::System,
            font_size: 19,
            local: None,
        }
    }
}

impl Preferences {
    #[cfg(not(test))]
    fn path() -> Result<PathBuf> {
        Ok(crate::storage::config()?.join("preferences.json"))
    }
    #[cfg(test)]
    fn path() -> Result<PathBuf> {
        thread_local! {
            static CONFIG: tempfile::TempDir = tempfile::tempdir().unwrap();
        }
        Ok(CONFIG.with(|dir| dir.path().join("preferences.json")))
    }
    fn validate(mut self) -> Self {
        if self.model >= MODELS.len() {
            self.model = 0;
        }
        if self.voice >= MODELS[self.model].voices.len() {
            self.voice = 0;
        }
        self.speed = self.speed.clamp(50, 250);
        self.font_size = self.font_size.clamp(15, 31);
        self
    }
    pub fn load() -> Result<Self> {
        let path = crate::storage::readable(&Self::path()?)?;
        if !path.try_exists()? {
            return Ok(Self::default());
        }
        let settings: Self = serde_json::from_slice(&fs::read(path)?)?;
        Ok(settings.validate())
    }
    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        let dir = path.parent().unwrap();
        fs::create_dir_all(dir)?;
        let temp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(temp.as_file(), self)?;
        temp.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_preferences_fall_back_to_safe_voice() {
        let old: Preferences =
            serde_json::from_str(r#"{"model":21,"voice":12,"speed":0}"#).unwrap();
        let valid = old.validate();
        assert_eq!(
            (valid.model, valid.voice, valid.speed, valid.hud),
            (0, 0, 50, true)
        );
    }
}
