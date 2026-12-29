use jiff::Timestamp;

use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::store::remote::git::{
    checkout_default_branch, checkout_ref, current_commit, validate_git_ref,
};
use crate::store::remote::paths::safe_checkout_path;
use crate::store::remote::registry::{read_repo, write_repo};
use crate::store::remote::update::refresh_repo_after_pull;
use crate::store::StorePaths;

pub fn set_repo_pin(store: &StorePaths, name: &str, pin: &str) -> Result<(), SkmError> {
    validate_git_ref(pin)?;
    update_repo_pin(store, name, Some(pin))
}

pub fn clear_repo_pin(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    update_repo_pin(store, name, None)
}

fn update_repo_pin(store: &StorePaths, name: &str, pin: Option<&str>) -> Result<(), SkmError> {
    store.ensure_initialized()?;
    let mut reg = read_repo(store, name)?;
    let checkout = safe_checkout_path(store, &reg)?;
    if !checkout.is_dir() {
        return Err(SkmError::Usage(format!(
            "checkout missing for remote `{name}`; run `skm doctor`"
        )));
    }

    match pin {
        Some(target) => checkout_ref(&checkout, target)?,
        None => checkout_default_branch(&checkout)?,
    }
    let commit = current_commit(&checkout)?;
    reg.pin = pin.map(ToString::to_string);
    reg.commit = Some(commit.clone());
    reg.updated_at = Timestamp::now().to_string();
    reg.last_pull_error = None;
    let skills_root = refresh_repo_after_pull(store, name, &commit)?;
    reg.skills_root = skills_root;
    write_repo(store, &reg)?;
    rebuild_from_store(store)?;
    Ok(())
}

pub fn show_repo_pin(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    let reg = read_repo(store, name)?;
    match &reg.pin {
        Some(pin) => println!("{name} pinned to {pin}"),
        None => println!("{name} tracks default branch"),
    }
    Ok(())
}
