use std::path::PathBuf;

use crate::config::PackRegistration;
use crate::store::StorePaths;

pub const CHECKOUT_REL_PREFIX: &str = "remotes/";

pub fn remotes_dir(store: &StorePaths) -> PathBuf {
    store.skm_dir().join("remotes")
}

/// Absolute path to a git checkout from its store-relative segment.
pub fn checkout_path(store: &StorePaths, checkout_rel: &str) -> PathBuf {
    store.skm_dir().join(checkout_rel)
}

pub fn checkout_path_for_reg(store: &StorePaths, reg: &PackRegistration) -> PathBuf {
    checkout_path(store, reg.checkout_rel().unwrap_or("remotes/missing"))
}
