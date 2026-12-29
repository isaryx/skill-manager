use std::fs;
use std::path::PathBuf;

use jiff::Timestamp;

use crate::config::{PackKind, PackRegistration, SkillMeta, PACK_VERSION};
use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::progress;
use crate::store::packs::registry::{find_remote_by_url, write_pack};
use crate::store::remote::discover::{find_skills_root, list_repo_skills};
use crate::store::remote::git::{clone_repo, current_commit};
use crate::store::remote::link::{collect_repo_library_links, install_library_symlinks};
use crate::store::remote::meta::{record_remote_skill_sync, RemoteSyncRecord};
use crate::store::remote::paths::{checkout_path, remotes_dir, safe_checkout_path};
use crate::store::remote::registry::resolve_alias;
use crate::store::remote::url::{
    checkout_relative_from_url, name_from_url, redact_url_userinfo, resolve_url,
};
use crate::store::{write_meta, StorePaths};
use crate::util::hash_directory;
use crate::util::is_path_inside;
use crate::util::skill_spec::check_skill_specs_for_import;

pub fn register_repo(
    store: &StorePaths,
    ref_str: &str,
    name_override: Option<&str>,
    strict: bool,
    pin: Option<&str>,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;

    let url = resolve_url(ref_str)?;
    let stored_url = redact_url_userinfo(&url);
    if let Some(existing) = find_remote_by_url(store, &url)? {
        if let Some(requested_pack) = name_override {
            if requested_pack != existing.name {
                return Err(SkmError::RepoUrlAlreadyRegistered {
                    url: stored_url,
                    existing_name: existing.name,
                });
            }
        }
        if let Some(requested_pin) = pin {
            if existing.pin.as_deref() != Some(requested_pin) {
                return Err(SkmError::Usage(format!(
                    "remote `{}` is already registered with pin `{}`; run `skm pack pin {} {requested_pin}` to change it",
                    existing.name,
                    existing.pin.as_deref().unwrap_or("default branch"),
                    existing.name
                )));
            }
        }
        progress::step(format!(
            "remote already registered as pack `{}`",
            existing.name
        ));
        return collect_repo_library_links(store, &existing.name);
    }

    let default_alias = name_from_url(ref_str)?;
    let alias = resolve_alias(store, &stored_url, &default_alias, name_override)?;
    let checkout_rel = checkout_relative_from_url(&url)?;

    let remotes = remotes_dir(store);
    fs::create_dir_all(&remotes)?;
    let checkout = checkout_path(store, &checkout_rel);
    if !is_path_inside(&remotes, &checkout) || checkout == remotes {
        return Err(SkmError::Usage(format!(
            "invalid remote checkout path: {checkout_rel}"
        )));
    }
    if checkout.symlink_metadata().is_ok() {
        return Err(SkmError::Usage(format!(
            "checkout path already exists: {}",
            checkout.display()
        )));
    }

    // Clone into a fresh sibling temp directory so a failed clone can never delete a
    // pre-existing checkout directory at `checkout`.
    static STAGING_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let seq = STAGING_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let staging = remotes.join(format!(".staging-{}-{}-{seq}", alias, std::process::id()));
    if staging.symlink_metadata().is_ok() {
        let _ = fs::remove_dir_all(&staging);
    }
    if let Err(err) = clone_repo(&url, &staging, pin) {
        let _ = fs::remove_dir_all(&staging);
        return Err(err);
    }
    if let Some(parent) = checkout.parent() {
        fs::create_dir_all(parent)?;
    }
    if let Err(err) = fs::rename(&staging, &checkout) {
        let _ = fs::remove_dir_all(&staging);
        return Err(SkmError::Io(err));
    }

    let skills_root = match find_skills_root(&checkout) {
        Ok(Some(root)) => root,
        Ok(None) => {
            progress::warn(format!(
                "no skills discovered in pack `{alias}`; registry kept for retry"
            ));
            if let Err(err) =
                write_empty_registration(store, &alias, &stored_url, &checkout_rel, pin)
            {
                let _ = fs::remove_dir_all(&checkout);
                return Err(err);
            }
            rebuild_from_store(store)?;
            return Ok(Vec::new());
        }
        Err(err) => {
            let _ = fs::remove_dir_all(&checkout);
            return Err(err);
        }
    };

    let result = (|| -> Result<Vec<String>, SkmError> {
        let skills = list_repo_skills(&checkout, &skills_root, &alias)?;
        let skill_paths: Vec<PathBuf> = skills.iter().map(|(_, p)| p.clone()).collect();
        check_skill_specs_for_import(&skill_paths, strict, None)?;

        let commit = current_commit(&checkout)?;
        let now = Timestamp::now().to_string();
        let reg = PackRegistration {
            version: PACK_VERSION,
            name: alias.clone(),
            kind: PackKind::Remote,
            updated_at: now.clone(),
            url: Some(stored_url.clone()),
            checkout: Some(checkout_rel),
            commit: Some(commit.clone()),
            skills_root: Some(skills_root.segment.clone()),
            cloned_at: Some(now.clone()),
            last_pull_error: None,
            pin: pin.map(ToString::to_string),
            source_path: None,
            transfer: None,
            imported_at: None,
        };
        write_pack(store, &reg)?;

        let checkout_abs = checkout.canonicalize().unwrap_or_else(|_| checkout.clone());
        let meta = SkillMeta {
            source_type: "remote".to_string(),
            path: checkout_abs.to_string_lossy().into_owned(),
            hash: hash_directory(&checkout)?,
            imported_at: now.clone(),
            transfer: "clone".to_string(),
            repo_name: Some(alias.clone()),
            remote_url: Some(stored_url),
            commit: Some(commit),
            synced_at: None,
        };
        write_meta(store, &alias, &toml::to_string_pretty(&meta)?)?;

        let installed = install_library_symlinks(store, &alias, &skills)?;
        record_remote_skill_sync(store, &reg, &skills, &checkout, RemoteSyncRecord::Full)?;
        rebuild_from_store(store)?;
        Ok(installed)
    })();

    let installed = match result {
        Ok(installed) => installed,
        Err(err) => {
            let _ = crate::store::remote::link::remove_repo_library_links(store, &alias);
            let _ = crate::store::remove_skill_meta(store, &alias);
            let _ = crate::store::packs::registry::delete_pack_registry(store, &alias);
            let _ = fs::remove_dir_all(&checkout);
            return Err(err);
        }
    };

    if installed.is_empty() {
        progress::warn(format!("no skills linked from pack `{alias}`"));
    }

    Ok(installed)
}

fn write_empty_registration(
    store: &StorePaths,
    alias: &str,
    url: &str,
    checkout_rel: &str,
    pin: Option<&str>,
) -> Result<(), SkmError> {
    let now = Timestamp::now().to_string();
    let mut reg = PackRegistration {
        version: PACK_VERSION,
        name: alias.to_string(),
        kind: PackKind::Remote,
        updated_at: now.clone(),
        url: Some(redact_url_userinfo(url)),
        checkout: Some(checkout_rel.to_string()),
        commit: None,
        skills_root: Some(String::new()),
        cloned_at: Some(now),
        last_pull_error: None,
        pin: pin.map(ToString::to_string),
        source_path: None,
        transfer: None,
        imported_at: None,
    };
    let checkout = safe_checkout_path(store, &reg)?;
    reg.commit = Some(current_commit(&checkout)?);
    write_pack(store, &reg)?;
    Ok(())
}
