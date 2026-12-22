//! New writes belong to Voxly. Do not move, overwrite or delete a Vox user's files.
use anyhow::{Context, Result};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub fn config() -> Result<PathBuf> {
    Ok(dirs::config_dir()
        .context("No configuration directory")?
        .join("voxly"))
}

pub fn env(key: &str) -> Option<OsString> {
    std::env::var_os(format!("VOXLY_{key}"))
        .or_else(|| std::env::var_os(format!("VOX_{key}")))
        .filter(|v| !v.is_empty())
}

/// Prefer even an empty Voxly library over a legacy one after Forget.
pub fn readable(path: &Path) -> Result<PathBuf> {
    if !path.try_exists()?
        && let Some(dir) = path.parent().filter(|p| p.ends_with("voxly"))
        && let (Some(root), Some(name)) = (dir.parent(), path.file_name())
    {
        let old = root.join("vox").join(name);
        if old.try_exists()? {
            return Ok(old);
        }
    }
    Ok(path.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn migration_is_read_only_and_never_resurrects_forgotten_entries() -> Result<()> {
        let root = tempfile::tempdir()?;
        let old = root.path().join("vox/shelf.json");
        let new = root.path().join("voxly/shelf.json");
        assert_eq!(readable(&new)?, new);
        fs::create_dir(root.path().join("vox"))?;
        fs::write(&old, b"old")?;
        assert_eq!(readable(&new)?, old);
        fs::create_dir(root.path().join("voxly"))?;
        fs::write(&new, b"[]")?;
        assert_eq!(readable(&new)?, new);
        assert_eq!(fs::read(old)?, b"old");
        Ok(())
    }
}
