use std::fs;
use std::path::PathBuf;

use chrono::Utc;

use crate::config::{RepoRegistration, SkillMeta};
use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::progress;
use crate::store::remote::discover::{find_skills_root, list_repo_skills};
use crate::store::remote::git::{clone_repo, current_commit};
use crate::store::remote::link::{collect_repo_library_links, install_library_symlinks};
use crate::store::remote::meta::{record_remote_skill_sync, RemoteSyncRecord};
use crate::store::remote::paths::{checkout_path, remotes_dir};
use crate::store::remote::registry::{find_by_url, resolve_alias, write_repo};
use crate::store::remote::url::{checkout_relative_from_url, name_from_url, resolve_url};
use crate::store::{write_meta, StorePaths};
use crate::util::skill_spec::check_skill_specs_for_import;
use crate::util::hash_directory;

pub fn register_repo(
    store: &StorePaths,
    ref_str: &str,
    name_override: Option<&str>,
    strict: bool,
    pin: Option<&str>,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;

    let url = resolve_url(ref_str)?;
    if let Some(existing) = find_by_url(store, &url)? {
        progress::step(format!(
            "remote already registered as `{}`",
            existing.name
        ));
        let ids = collect_repo_library_links(store, &existing.name)?;
        for id in &ids {
            println!("{id}");
        }
        return Ok(ids);
    }

    let default_alias = name_from_url(ref_str)?;
    let alias = resolve_alias(store, &url, &default_alias, name_override)?;
    let checkout_rel = checkout_relative_from_url(&url)?;

    fs::create_dir_all(remotes_dir(store))?;
    let checkout = checkout_path(store, &checkout_rel);

    if let Err(err) = clone_repo(&url, &checkout, pin) {
        if checkout.exists() {
            let _ = fs::remove_dir_all(&checkout);
        }
        return Err(err);
    }

    let skills_root = match find_skills_root(&checkout)? {
        Some(root) => root,
        None => {
            progress::warn(format!(
                "no skills discovered in repository `{alias}`; registry kept for retry"
            ));
            write_empty_registration(store, &alias, &url, &checkout_rel, pin)?;
            rebuild_from_store(store)?;
            return Ok(Vec::new());
        }
    };

    let skills = list_repo_skills(&checkout, &skills_root, &alias)?;
    let skill_paths: Vec<PathBuf> = skills.iter().map(|(_, p)| p.clone()).collect();
    if let Err(err) = check_skill_specs_for_import(&skill_paths, strict, None) {
        let _ = fs::remove_dir_all(&checkout);
        return Err(err);
    }

    let commit = current_commit(&checkout)?;
    let now = Utc::now().to_rfc3339();
    let reg = RepoRegistration {
        version: 1,
        name: alias.clone(),
        url: url.clone(),
        checkout: checkout_rel,
        commit: commit.clone(),
        skills_root: skills_root.segment.clone(),
        cloned_at: now.clone(),
        updated_at: now.clone(),
        last_pull_error: None,
        pin: pin.map(ToString::to_string),
    };
    write_repo(store, &reg)?;

    let checkout_abs = checkout.canonicalize().unwrap_or_else(|_| checkout.clone());
    let meta = SkillMeta {
        source_type: "remote".to_string(),
        path: checkout_abs.to_string_lossy().into_owned(),
        hash: hash_directory(&checkout)?,
        imported_at: now,
        transfer: "clone".to_string(),
        repo_name: Some(alias.clone()),
        remote_url: Some(url),
        commit: Some(commit),
        synced_at: None,
    };
    write_meta(store, &alias, &toml::to_string_pretty(&meta)?)?;

    let installed = install_library_symlinks(store, &alias, &skills)?;
    record_remote_skill_sync(store, &reg, &skills, &checkout, RemoteSyncRecord::Full)?;
    rebuild_from_store(store)?;

    if installed.is_empty() {
        progress::warn(format!("no skills linked from repository `{alias}`"));
    }

    for id in &installed {
        println!("{id}");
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
    let checkout = checkout_path(store, checkout_rel);
    let commit = current_commit(&checkout)?;
    let now = Utc::now().to_rfc3339();
    let reg = RepoRegistration {
        version: 1,
        name: alias.to_string(),
        url: url.to_string(),
        checkout: checkout_rel.to_string(),
        commit,
        skills_root: String::new(),
        cloned_at: now.clone(),
        updated_at: now,
        last_pull_error: None,
        pin: pin.map(ToString::to_string),
    };
    write_repo(store, &reg)?;
    Ok(())
}
