use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

pub fn get_data_dir() -> PathBuf {
    data_root().join("env-vault")
}

pub fn app_data_directories(additional_roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = vec![data_root()];
    if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local").join("share"));
    }
    roots.extend_from_slice(additional_roots);

    let mut directories = Vec::new();
    for root in roots {
        for name in ["env-vault", "envault"] {
            let directory = root.join(name);
            if !directories.contains(&directory) {
                directories.push(directory);
            }
        }
    }
    directories
}

pub fn remove_app_data(additional_roots: &[PathBuf]) -> Result<()> {
    remove_directories(app_data_directories(additional_roots))
}

fn remove_directories(directories: impl IntoIterator<Item = PathBuf>) -> Result<()> {
    for directory in directories {
        match std::fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.file_type().is_dir() => {
                std::fs::remove_dir_all(&directory)?;
            }
            Ok(_) => std::fs::remove_file(&directory)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

pub fn migrate_legacy_data_dir() -> Result<()> {
    migrate_data_dir(&data_root())
}

fn data_root() -> PathBuf {
    std::env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .ok()
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
            Path::new(&home).join(".local").join("share")
        })
}

fn migrate_data_dir(data_root: &Path) -> Result<()> {
    let legacy_dir = data_root.join("envault");
    let data_dir = data_root.join("env-vault");

    if legacy_dir.exists() {
        if data_dir.exists() {
            bail!(
                "Both {} and {} exist; refusing to merge env-vault data automatically",
                legacy_dir.display(),
                data_dir.display()
            );
        }
        std::fs::rename(legacy_dir, data_dir)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_legacy_data_directory_without_overwriting_existing_data() {
        let temp_dir = tempfile::tempdir().unwrap();
        let legacy = temp_dir.path().join("envault");
        let current = temp_dir.path().join("env-vault");
        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join("secrets.db"), b"existing database").unwrap();

        migrate_data_dir(temp_dir.path()).unwrap();

        assert!(!legacy.exists());
        assert_eq!(
            std::fs::read(current.join("secrets.db")).unwrap(),
            b"existing database"
        );
    }

    #[test]
    fn refuses_to_merge_legacy_data_when_new_directory_exists() {
        let temp_dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp_dir.path().join("envault")).unwrap();
        std::fs::create_dir(temp_dir.path().join("env-vault")).unwrap();

        assert!(migrate_data_dir(temp_dir.path()).is_err());
    }

    #[test]
    fn removes_current_and_legacy_data_without_touching_siblings() {
        let temp_dir = tempfile::tempdir().unwrap();
        let current = temp_dir.path().join("env-vault");
        let legacy = temp_dir.path().join("envault");
        let unrelated = temp_dir.path().join("other-app");
        std::fs::create_dir(&current).unwrap();
        std::fs::create_dir(&legacy).unwrap();
        std::fs::create_dir(&unrelated).unwrap();
        std::fs::write(current.join("secrets.db"), b"secret data").unwrap();

        remove_directories([current.clone(), legacy.clone()]).unwrap();

        assert!(!current.exists());
        assert!(!legacy.exists());
        assert!(unrelated.exists());
    }
}
