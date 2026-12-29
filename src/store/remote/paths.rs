use std::path::{Component, Path, PathBuf};

use crate::config::PackRegistration;
use crate::error::SkmError;
use crate::store::StorePaths;

pub const CHECKOUT_REL_PREFIX: &str = "remotes/";

pub fn validate_checkout_rel(checkout_rel: &str, path: &Path) -> Result<(), SkmError> {
    let invalid = |msg: &str| SkmError::InvalidStore {
        path: path.to_path_buf(),
        message: msg.to_string(),
    };
    if checkout_rel.is_empty() || checkout_rel.contains('\\') {
        return Err(invalid("invalid remote pack checkout path"));
    }
    let Some(rest) = checkout_rel.strip_prefix(CHECKOUT_REL_PREFIX) else {
        return Err(invalid("remote pack checkout must start with `remotes/`"));
    };
    if rest.is_empty() {
        return Err(invalid("remote pack checkout path cannot be empty"));
    }
    let mut has_normal = false;
    for comp in Path::new(rest).components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s == "." || s == ".." {
                    return Err(invalid(
                        "remote pack checkout path contains invalid segment",
                    ));
                }
                has_normal = true;
            }
            _ => {
                return Err(invalid(
                    "remote pack checkout path must contain only relative path segments",
                ));
            }
        }
    }
    if !has_normal {
        return Err(invalid("remote pack checkout path cannot be empty"));
    }
    Ok(())
}

pub fn remotes_dir(store: &StorePaths) -> PathBuf {
    store.skm_dir().join("remotes")
}

/// Absolute path to a git checkout from its store-relative segment.
pub fn checkout_path(store: &StorePaths, checkout_rel: &str) -> PathBuf {
    store.skm_dir().join(checkout_rel)
}

/// Validated absolute path to a git checkout guaranteed to stay under `.skm/remotes/`.
pub fn safe_checkout_path(store: &StorePaths, reg: &PackRegistration) -> Result<PathBuf, SkmError> {
    let rel = reg.checkout_rel()?;
    let reg_path = PathBuf::from(format!(".skm/packs/{}.toml", reg.name));
    validate_checkout_rel(rel, &reg_path)?;
    let path = checkout_path(store, rel);
    let base = remotes_dir(store);
    if !crate::util::is_path_inside(&base, &path) || crate::util::paths_equal(&base, &path) {
        return Err(SkmError::InvalidStore {
            path: reg_path,
            message: format!("remote pack checkout escapes remotes directory: {rel}"),
        });
    }
    Ok(path)
}

pub fn checkout_path_for_reg(store: &StorePaths, reg: &PackRegistration) -> PathBuf {
    checkout_path(store, reg.checkout_rel().unwrap_or("remotes/missing"))
}
