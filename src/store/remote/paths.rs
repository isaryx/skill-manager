use std::path::{Path, PathBuf};

use crate::config::RepoRegistration;
use crate::store::StorePaths;

pub const CHECKOUT_REL_PREFIX: &str = "remotes/";

pub fn remotes_dir(store: &StorePaths) -> PathBuf {
    store.skm_dir().join("remotes")
}

pub fn repos_dir(store: &StorePaths) -> PathBuf {
    store.skm_dir().join("repos")
}

/// Registry file for a remote alias (library / skill-id prefix).
pub fn repo_registry_file(store: &StorePaths, alias: &str) -> PathBuf {
    repos_dir(store).join(format!("{alias}.toml"))
}

/// Absolute path to a git checkout from its store-relative segment.
pub fn checkout_path(store: &StorePaths, checkout_rel: &str) -> PathBuf {
    store.skm_dir().join(checkout_rel)
}

pub fn checkout_path_for_reg(store: &StorePaths, reg: &RepoRegistration) -> PathBuf {
    checkout_path(store, &reg.checkout)
}

/// Legacy flat layout: `remotes/<alias>/`.
pub fn legacy_checkout_relative(alias: &str) -> String {
    format!("{CHECKOUT_REL_PREFIX}{alias}")
}

/// True when `checkout` uses the pre-0.6 flat `remotes/<alias>/` layout.
pub fn is_legacy_checkout(checkout: &str, alias: &str) -> bool {
    checkout == legacy_checkout_relative(alias)
}

/// Parent directory for a checkout relative path (e.g. `remotes/owner` for `remotes/owner/repo`).
pub fn checkout_parent_dir(store: &StorePaths, checkout_rel: &str) -> PathBuf {
    checkout_path(store, checkout_rel)
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| remotes_dir(store))
}
