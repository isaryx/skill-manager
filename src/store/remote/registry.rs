use std::fs;
use std::io::{self, IsTerminal};
use std::path::Path;

use dialoguer::Input;

use crate::config::RepoRegistration;
use crate::error::SkmError;
use crate::progress;
use crate::store::remote::paths::{
    checkout_path, checkout_path_for_reg, is_legacy_checkout, legacy_checkout_relative,
    repo_registry_file, repos_dir,
};
use crate::store::remote::url::{checkout_relative_from_url, normalize_url, suggest_alias};
use crate::store::StorePaths;
use crate::util::validate_store_entry_name;

pub fn list_repos(store: &StorePaths) -> Result<Vec<RepoRegistration>, SkmError> {
    let dir = repos_dir(store);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut repos = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let mut reg = read_repo_file(&path)?;
        if migrate_legacy_checkout(store, &mut reg)? {
            write_repo(store, &reg)?;
        }
        repos.push(reg);
    }
    repos.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(repos)
}

pub fn read_repo(store: &StorePaths, alias: &str) -> Result<RepoRegistration, SkmError> {
    let path = repo_registry_file(store, alias);
    if !path.is_file() {
        return Err(SkmError::RepoNotFound(alias.to_string()));
    }
    let mut reg = read_repo_file(&path)?;
    if migrate_legacy_checkout(store, &mut reg)? {
        write_repo(store, &reg)?;
    }
    Ok(reg)
}

pub fn write_repo(store: &StorePaths, reg: &RepoRegistration) -> Result<(), SkmError> {
    fs::create_dir_all(repos_dir(store))?;
    let content = toml::to_string_pretty(reg)?;
    fs::write(repo_registry_file(store, &reg.name), content)?;
    Ok(())
}

pub fn find_by_url(store: &StorePaths, url: &str) -> Result<Option<RepoRegistration>, SkmError> {
    let needle = normalize_url(url);
    for reg in list_repos(store)? {
        if normalize_url(&reg.url) == needle {
            return Ok(Some(reg));
        }
    }
    Ok(None)
}

/// True when a library alias is already used by a registry entry or on-disk store path.
pub fn alias_in_use(store: &StorePaths, alias: &str) -> Result<bool, SkmError> {
    if repo_registry_file(store, alias).is_file() {
        return Ok(true);
    }
    Ok(store.skill_dir(alias).exists())
}

/// Resolve the library alias for a new remote, prompting or suggesting on collision.
pub fn resolve_alias(
    store: &StorePaths,
    url: &str,
    default_alias: &str,
    name_override: Option<&str>,
) -> Result<String, SkmError> {
    let requested = name_override.unwrap_or(default_alias);
    validate_store_entry_name(requested)?;

    if !alias_in_use(store, requested)? {
        return Ok(requested.to_string());
    }

    let suggestion = suggest_alias(url, default_alias);
    validate_store_entry_name(&suggestion)?;

    if name_override.is_some() {
        return Err(SkmError::Usage(format!(
            "alias `{requested}` is already in use; try --name {suggestion}"
        )));
    }

    progress::warn(format!("alias `{requested}` is already in use"));
    progress::step(format!("suggested alias: `{suggestion}`"));

    if !io::stdin().is_terminal() {
        return Err(SkmError::Usage(format!(
            "alias `{requested}` is already in use; pass --name {suggestion}"
        )));
    }

    let chosen: String = Input::new()
        .with_prompt(format!("Library alias for this remote (default: {suggestion})"))
        .default(suggestion.clone())
        .validate_with(|input: &String| {
            validate_store_entry_name(input).map_err(|e| e.to_string())?;
            match alias_in_use(store, input) {
                Ok(in_use) if in_use => Err(format!("alias `{input}` is already in use")),
                Ok(_) => Ok(()),
                Err(err) => Err(err.to_string()),
            }
        })
        .interact_text()
        .map_err(|_| SkmError::SelectionCancelled)?;

    Ok(chosen)
}

/// Move flat `remotes/<alias>/` checkouts to URL-derived paths for existing registrations.
pub fn migrate_legacy_checkout(
    store: &StorePaths,
    reg: &mut RepoRegistration,
) -> Result<bool, SkmError> {
    if !is_legacy_checkout(&reg.checkout, &reg.name) {
        return Ok(false);
    }

    let target_rel = checkout_relative_from_url(&reg.url)?;
    if reg.checkout == target_rel {
        return Ok(false);
    }

    let old_path = checkout_path(store, &reg.checkout);
    let new_path = checkout_path(store, &target_rel);
    if old_path.is_dir() && !new_path.exists() {
        if let Some(parent) = new_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(&old_path, &new_path)?;
    }

    reg.checkout = target_rel;
    Ok(true)
}

pub fn delete_repo_registry(store: &StorePaths, alias: &str) -> Result<(), SkmError> {
    let path = repo_registry_file(store, alias);
    if path.is_file() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn read_repo_file(path: &Path) -> Result<RepoRegistration, SkmError> {
    let content = fs::read_to_string(path)?;
    let reg: RepoRegistration = toml::from_str(&content).map_err(|e| SkmError::InvalidStore {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    if reg.checkout.is_empty() {
        let mut reg = reg;
        reg.checkout = legacy_checkout_relative(&reg.name);
        return Ok(reg);
    }
    Ok(reg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::init_store_layout;
    use tempfile::TempDir;

    #[test]
    fn migrate_moves_flat_checkout_to_owner_repo_layout() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let old_rel = legacy_checkout_relative("myskills");
        let old_path = checkout_path(&store, &old_rel);
        fs::create_dir_all(&old_path).unwrap();

        let mut reg = RepoRegistration {
            version: 1,
            name: "myskills".into(),
            url: "https://github.com/jverhoeks/myskills.git".into(),
            checkout: old_rel,
            commit: "abc".into(),
            skills_root: "skills".into(),
            cloned_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            last_pull_error: None,
            pin: None,
        };

        assert!(migrate_legacy_checkout(&store, &mut reg).unwrap());
        assert_eq!(reg.checkout, "remotes/jverhoeks/myskills");
        assert!(checkout_path_for_reg(&store, &reg).is_dir());
        assert!(!checkout_path(&store, "remotes/myskills").exists());
    }
}
