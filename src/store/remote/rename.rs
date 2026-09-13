use std::fs;
use std::path::Path;

use crate::config::SkillMeta;
use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::progress;
use crate::store::profiles::rename_repo_prefix_in_profiles;
use crate::store::remote::link::collect_repo_library_links;
use crate::store::remote::paths::repo_registry_file;
use crate::store::remote::registry::{
    alias_in_use, delete_repo_registry, read_repo, write_repo,
};
use crate::store::{remove_skill_meta, write_meta, StorePaths};
use crate::util::validate_store_entry_name;

pub fn rename_repo(
    store: &StorePaths,
    old_alias: &str,
    new_alias: &str,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;
    validate_store_entry_name(new_alias)?;

    if old_alias == new_alias {
        return Ok(Vec::new());
    }

    let reg = read_repo(store, old_alias)?;
    if alias_in_use(store, new_alias)? && new_alias != old_alias {
        return Err(SkmError::Usage(format!(
            "alias `{new_alias}` is already in use"
        )));
    }

    let skill_ids = collect_repo_library_links(store, old_alias)?;
    let old_prefix = format!("{old_alias}/");

    for id in &skill_ids {
        let new_id = if id == old_alias {
            new_alias.to_string()
        } else if let Some(rest) = id.strip_prefix(&old_prefix) {
            format!("{new_alias}/{rest}")
        } else {
            continue;
        };
        move_library_link(store, id, &new_id)?;
        move_skill_meta(store, id, &new_id, new_alias)?;
    }

    move_bundle_meta(store, old_alias, new_alias)?;

    let mut updated = reg;
    updated.name = new_alias.to_string();
    write_repo(store, &updated)?;
    delete_repo_registry(store, old_alias)?;

    let profiles = rename_repo_prefix_in_profiles(store, old_alias, new_alias)?;
    rebuild_from_store(store)?;

    progress::step(format!(
        "renamed remote `{old_alias}` → `{new_alias}` ({} skill(s))",
        skill_ids.len()
    ));
    if !profiles.is_empty() {
        progress::step(format!("updated profiles: {}", profiles.join(", ")));
    }

    Ok(profiles)
}

fn move_library_link(store: &StorePaths, old_id: &str, new_id: &str) -> Result<(), SkmError> {
    let old_path = store.skill_dir(old_id);
    if !old_path.is_symlink() {
        return Ok(());
    }
    let target = fs::read_link(&old_path)?;
    let new_path = store.skill_dir(new_id);
    if let Some(parent) = new_path.parent() {
        fs::create_dir_all(parent)?;
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&target, &new_path)?;
    }
    #[cfg(not(unix))]
    {
        return Err(SkmError::Usage(
            "symlinks are not supported on this platform".to_string(),
        ));
    }
    fs::remove_file(&old_path)?;
    prune_empty_parents(store, &old_path);
    Ok(())
}

fn move_skill_meta(
    store: &StorePaths,
    old_id: &str,
    new_id: &str,
    new_alias: &str,
) -> Result<(), SkmError> {
    let old_meta = store.meta_file(old_id);
    if !old_meta.is_file() {
        return Ok(());
    }
    let content = fs::read_to_string(&old_meta)?;
    let mut meta: SkillMeta = toml::from_str(&content)?;
    meta.repo_name = Some(new_alias.to_string());
    write_meta(store, new_id, &toml::to_string_pretty(&meta)?)?;
    remove_skill_meta(store, old_id)?;
    Ok(())
}

fn move_bundle_meta(store: &StorePaths, old_alias: &str, new_alias: &str) -> Result<(), SkmError> {
    let old_path = store.meta_file(old_alias);
    if !old_path.is_file() {
        return Ok(());
    }
    let content = fs::read_to_string(&old_path)?;
    let mut meta: SkillMeta = toml::from_str(&content)?;
    meta.repo_name = Some(new_alias.to_string());
    write_meta(store, new_alias, &toml::to_string_pretty(&meta)?)?;
    remove_skill_meta(store, old_alias)?;
    Ok(())
}

fn prune_empty_parents(store: &StorePaths, start: &Path) {
    let Some(mut dir) = start.parent().map(Path::to_path_buf) else {
        return;
    };
    while dir.starts_with(store.root()) && dir != store.root() {
        let empty = fs::read_dir(&dir)
            .ok()
            .is_some_and(|mut entries| entries.next().is_none());
        if !empty {
            break;
        }
        let parent = dir.parent().map(Path::to_path_buf);
        let _ = fs::remove_dir(&dir);
        dir = parent.unwrap_or_else(|| store.root().to_path_buf());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::init_store_layout;
    use tempfile::TempDir;

    #[test]
    fn rename_updates_library_symlink_and_meta() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let target = tmp.path().join("target");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("SKILL.md"), "# deploy").unwrap();

        let old_link = store.skill_dir("old/deploy");
        fs::create_dir_all(old_link.parent().unwrap()).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &old_link).unwrap();

        let meta = SkillMeta {
            source_type: "remote".into(),
            path: target.to_string_lossy().into_owned(),
            hash: "sha256:test".into(),
            imported_at: "2026-01-01T00:00:00Z".into(),
            transfer: "clone".into(),
            repo_name: Some("old".into()),
            remote_url: Some("https://github.com/o/r.git".into()),
            commit: Some("abc".into()),
            synced_at: None,
        };
        write_meta(&store, "old/deploy", &toml::to_string_pretty(&meta).unwrap()).unwrap();

        let reg = crate::config::RepoRegistration {
            version: 1,
            name: "old".into(),
            url: "https://github.com/o/r.git".into(),
            checkout: "remotes/o/r".into(),
            commit: "abc".into(),
            skills_root: "skills".into(),
            cloned_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            last_pull_error: None,
            pin: None,
        };
        write_repo(&store, &reg).unwrap();

        rename_repo(&store, "old", "new").unwrap();

        assert!(store.skill_dir("new/deploy").is_symlink());
        assert!(!store.skill_dir("old/deploy").exists());
        assert!(store.meta_file("new/deploy").is_file());
        assert!(!store.meta_file("old/deploy").exists());
        assert!(repo_registry_file(&store, "new").is_file());
        assert!(!repo_registry_file(&store, "old").exists());
    }
}
