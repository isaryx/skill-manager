use std::fs;
use std::io::{self, IsTerminal};

use dialoguer::Confirm;

use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::progress;
use crate::store::packs::registry::{delete_pack_registry, read_pack};
use crate::store::profiles::{
    load_profile, profiles_referencing_pack_prefix, remove_skills_from_profiles,
};
use crate::store::remote::link::remove_repo_library_links;
use crate::store::remote::meta::remove_remote_skill_meta;
use crate::store::remote::paths::safe_checkout_path;
use crate::store::skills::{read_disabled_ids, write_disabled_ids};
use crate::store::StorePaths;

pub fn remove_pack(
    store: &StorePaths,
    name: &str,
    force: bool,
    dry_run: bool,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;
    crate::util::validate_store_entry_name(name)?;
    let pack = read_pack(store, name)?;

    let refs = profiles_referencing_pack_prefix(store, name)?;
    if dry_run {
        let kind = if pack.is_remote() { "remote" } else { "local" };
        let skill_ids = crate::store::packs::registry::collect_pack_skill_ids(store, &pack)?;
        progress::step(format!(
            "(dry-run) would remove {kind} pack `{name}` ({} skill(s))",
            skill_ids.len()
        ));
        if pack.is_remote() {
            let checkout = safe_checkout_path(store, &pack)?;
            progress::step(format!(
                "(dry-run) would delete checkout: {}",
                progress::display_path(&checkout)
            ));
        }
        if refs.is_empty() {
            progress::step("(dry-run) no profiles reference this pack");
        } else {
            progress::step(format!(
                "(dry-run) profiles referencing this pack: {}",
                refs.join(", ")
            ));
        }
        return Ok(Vec::new());
    }

    if !refs.is_empty() && !force {
        let profiles = refs.join(", ");
        return Err(SkmError::PackReferencedByProfiles {
            name: name.to_string(),
            profiles,
        });
    }

    if !force {
        if !io::stdin().is_terminal() {
            return Err(SkmError::RefuseNonInteractiveRm);
        }
        let kind = if pack.is_remote() { "remote" } else { "local" };
        let mut message = format!(
            "Remove {kind} pack `{name}` from the store? This deletes its library entries."
        );
        if pack.is_remote() {
            message.push_str(" The git checkout is removed too.");
        }
        match Confirm::new()
            .with_prompt(message)
            .default(false)
            .interact_opt()
            .map_err(|_| SkmError::SelectionCancelled)?
        {
            Some(true) => {}
            _ => return Ok(Vec::new()),
        }
    }

    progress::step(format!("removing pack `{name}`"));

    let mut updated_profiles = Vec::new();
    if force && !refs.is_empty() {
        let skill_ids = pack_skill_ids_for_removal(store, name, &refs)?;
        updated_profiles = remove_skills_from_profiles(store, &skill_ids)?;
        if !updated_profiles.is_empty() {
            progress::step(format!("updated profiles: {}", updated_profiles.join(", ")));
        }
    }

    let skill_ids = crate::store::packs::registry::collect_pack_skill_ids(store, &pack)?;
    for id in &skill_ids {
        remove_remote_skill_meta(store, id)?;
    }

    if pack.is_local() {
        let pack_root = store.skill_dir(name);
        if pack_root.is_dir() {
            fs::remove_dir_all(&pack_root)?;
        }
    } else {
        remove_repo_library_links(store, name)?;
    }
    if pack.is_remote() {
        let checkout = safe_checkout_path(store, &pack)?;
        if checkout.symlink_metadata().is_ok() {
            fs::remove_dir_all(&checkout)?;
        }
    }
    remove_bundle_meta(store, name)?;
    prune_disabled_prefix(store, name)?;
    delete_pack_registry(store, name)?;

    rebuild_from_store(store)?;
    Ok(updated_profiles)
}

fn prune_disabled_prefix(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    let prefix = format!("{name}/");
    let disabled = read_disabled_ids(store)?;
    let remaining: Vec<String> = disabled
        .iter()
        .filter(|id| id.as_str() != name && !id.starts_with(&prefix))
        .cloned()
        .collect();
    if remaining.len() != disabled.len() {
        write_disabled_ids(store, &remaining)?;
    }
    Ok(())
}

fn remove_bundle_meta(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    let path = store.meta_file(name);
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn pack_skill_ids_for_removal(
    store: &StorePaths,
    name: &str,
    refs: &[String],
) -> Result<Vec<String>, SkmError> {
    let prefix = format!("{name}/");
    let mut ids = Vec::new();
    for profile in refs {
        for entry in load_profile(store, profile)?.skill {
            if (entry.id == name || entry.id.starts_with(&prefix)) && !ids.contains(&entry.id) {
                ids.push(entry.id);
            }
        }
    }
    Ok(ids)
}
