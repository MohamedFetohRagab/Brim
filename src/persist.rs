//! One atomic JSON persistence helper for every store
//! (audit M10): serialize, write tmp in same dir, fsync,
//! rename. Load is size-capped; corrupt files preserved .bad.

use std::io::Write;
use std::path::Path;

pub const MAX_JSON_BYTES: u64 = 64 * 1024 * 1024;

pub fn save_json<T: serde::Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(meta) = std::fs::metadata(path) else {
        return T::default();
    };
    if meta.len() > MAX_JSON_BYTES {
        crate::log::error(&format!(
            "json store too large, ignoring: {}",
            path.display()
        ));
        return T::default();
    }
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(v) => v,
            Err(e) => {
                crate::log::error(&format!("json store corrupt {}: {e}", path.display()));
                let bad = path.with_extension("json.bad");
                let _ = std::fs::copy(path, bad);
                T::default()
            }
        },
        Err(_) => T::default(),
    }
}

/// Remove stale tmp files left by interrupted saves.
pub fn clean_tmp(dir: &Path) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "tmp") {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip_and_corrupt_bad() {
        let dir = std::env::temp_dir().join(format!("brim-persist-{}", std::process::id()));
        let path = dir.join("x.json");
        save_json(&path, &vec![1, 2, 3]).unwrap();
        assert_eq!(load_json::<Vec<i32>>(&path), vec![1, 2, 3]);
        std::fs::write(&path, "{nope").unwrap();
        assert_eq!(load_json::<Vec<i32>>(&path), Vec::<i32>::new());
        assert!(dir.join("x.json.bad").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
