use std::path::PathBuf;

use crate::store::StorePaths;

pub fn packs_dir(store: &StorePaths) -> PathBuf {
    store.skm_dir().join("packs")
}

pub fn pack_registry_file(store: &StorePaths, name: &str) -> PathBuf {
    packs_dir(store).join(format!("{name}.toml"))
}
