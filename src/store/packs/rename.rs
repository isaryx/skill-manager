use std::fs;
use std::path::Path;

use crate::config::{PackKind, SkillMeta};
use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::progress;
use crate::store::packs::registry::{
    collect_pack_skill_ids, delete_pack_registry, pack_name_in_use, read_pack, write_pack,
};
use crate::store::profiles::rename_pack_prefix_in_profiles;
use crate::store::skills::{read_disabled_ids, write_disabled_ids};
use crate::store::{remove_skill_meta, write_meta, StorePaths};
use crate::util::validate_store_entry_name;

pub fn rename_pack(
    store: &StorePaths,
    old_name: &str,
    new_name: &str,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;
    validate_store_entry_name(old_name)?;
    validate_store_entry_name(new_name)?;

    if old_name == new_name {
        return Ok(Vec::new());
    }

    let reg = read_pack(store, old_name)?;
    if pack_name_in_use(store, new_name)? {
        return Err(SkmError::Usage(format!(
            "pack `{new_name}` is already in use"
        )));
    }

    let skill_ids = collect_pack_skill_ids(store, &reg)?;
    let old_root = store.skill_dir(old_name);
    let new_root = store.skill_dir(new_name);
    let mut moved_symlinks: Vec<(String, String)> = Vec::new();
    let mut moved_metas: Vec<(String, String, String)> = Vec::new();
    let mut local_dir_moved = false;
    let mut wrote_new_pack = false;
    let mut deleted_old_pack = false;
    let mut prev_disabled: Option<Vec<String>> = None;
    let mut renamed_profiles = false;

    let run = (|| -> Result<Vec<String>, SkmError> {
        match reg.kind {
            PackKind::Remote => {
                for id in &skill_ids {
                    let new_id = remap_skill_id(old_name, new_name, id);
                    if move_library_symlink(store, id, &new_id)? {
                        moved_symlinks.push((id.clone(), new_id.clone()));
                    }
                    if let Some(old_content) = move_meta_with_alias(store, id, &new_id, new_name)? {
                        moved_metas.push((id.clone(), new_id, old_content));
                    }
                }
            }
            PackKind::Local => {
                if old_root.is_dir() {
                    if new_root.exists() {
                        return Err(SkmError::DestinationExists(new_root.clone()));
                    }
                    if let Some(parent) = new_root.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::rename(&old_root, &new_root)?;
                    local_dir_moved = true;
                }
                for id in &skill_ids {
                    if id == old_name {
                        continue;
                    }
                    let new_id = remap_skill_id(old_name, new_name, id);
                    if let Some(old_content) = move_meta_with_alias(store, id, &new_id, new_name)? {
                        moved_metas.push((id.clone(), new_id, old_content));
                    }
                }
            }
        }

        if let Some(old_content) = move_meta_with_alias(store, old_name, new_name, new_name)? {
            moved_metas.push((old_name.to_string(), new_name.to_string(), old_content));
        }

        let mut updated = reg.clone();
        updated.name = new_name.to_string();
        updated.updated_at = jiff::Timestamp::now().to_string();
        write_pack(store, &updated)?;
        wrote_new_pack = true;
        delete_pack_registry(store, old_name)?;
        deleted_old_pack = true;

        let disabled = read_disabled_ids(store)?;
        prev_disabled = Some(disabled.iter().cloned().collect());
        let mut remapped_disabled: Vec<String> = disabled
            .into_iter()
            .map(|id| remap_skill_id(old_name, new_name, &id))
            .collect();
        remapped_disabled.sort();
        remapped_disabled.dedup();
        write_disabled_ids(store, &remapped_disabled)?;

        let profiles = rename_pack_prefix_in_profiles(store, old_name, new_name)?;
        renamed_profiles = true;
        rebuild_from_store(store)?;
        Ok(profiles)
    })();

    let profiles = match run {
        Ok(profiles) => profiles,
        Err(err) => {
            if renamed_profiles {
                let _ = rename_pack_prefix_in_profiles(store, new_name, old_name);
            }
            if let Some(orig_disabled) = prev_disabled {
                let _ = write_disabled_ids(store, &orig_disabled);
            }
            if deleted_old_pack {
                let _ = write_pack(store, &reg);
            }
            if wrote_new_pack {
                let _ = delete_pack_registry(store, new_name);
            }
            for (old_id, new_id, old_content) in moved_metas.into_iter().rev() {
                let _ = write_meta(store, &old_id, &old_content);
                let _ = remove_skill_meta(store, &new_id);
            }
            for (old_id, new_id) in moved_symlinks.into_iter().rev() {
                let _ = move_library_symlink(store, &new_id, &old_id);
            }
            if local_dir_moved && new_root.is_dir() && !old_root.exists() {
                let _ = fs::rename(&new_root, &old_root);
            }
            return Err(err);
        }
    };

    prune_empty_meta_dir(store, old_name);

    progress::step(format!(
        "renamed pack `{old_name}` → `{new_name}` ({} skill(s))",
        skill_ids.len()
    ));
    if !profiles.is_empty() {
        progress::step(format!("updated profiles: {}", profiles.join(", ")));
    }

    Ok(profiles)
}

fn remap_skill_id(old_name: &str, new_name: &str, id: &str) -> String {
    if id == old_name {
        return new_name.to_string();
    }
    let prefix = format!("{old_name}/");
    if let Some(rest) = id.strip_prefix(&prefix) {
        format!("{new_name}/{rest}")
    } else {
        id.to_string()
    }
}

fn move_library_symlink(store: &StorePaths, old_id: &str, new_id: &str) -> Result<bool, SkmError> {
    let old_path = store.skill_dir(old_id);
    if !old_path.is_symlink() {
        return Ok(false);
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
    Ok(true)
}

fn move_meta_with_alias(
    store: &StorePaths,
    old_id: &str,
    new_id: &str,
    new_alias: &str,
) -> Result<Option<String>, SkmError> {
    let old_meta = store.meta_file(old_id);
    if !old_meta.is_file() {
        return Ok(None);
    }
    let old_content = fs::read_to_string(&old_meta)?;
    let mut meta: SkillMeta = toml::from_str(&old_content)?;
    meta.repo_name = Some(new_alias.to_string());
    write_meta(store, new_id, &toml::to_string_pretty(&meta)?)?;
    remove_skill_meta(store, old_id)?;
    Ok(Some(old_content))
}

fn prune_empty_meta_dir(store: &StorePaths, pack_name: &str) {
    let meta_dir = store.meta_dir().join(pack_name);
    if meta_dir.is_dir()
        && fs::read_dir(&meta_dir)
            .ok()
            .is_some_and(|mut entries| entries.next().is_none())
    {
        let _ = fs::remove_dir(&meta_dir);
    }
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
    use crate::config::PackRegistration;
    use crate::store::init_store_layout;
    use crate::store::packs::paths::pack_registry_file;
    use crate::store::packs::registry::write_pack;
    use tempfile::TempDir;

    #[test]
    fn rename_local_pack_moves_tree_and_registry() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let skill = store.skill_dir("old/deploy");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# deploy").unwrap();

        write_pack(
            &store,
            &PackRegistration {
                version: 1,
                name: "old".into(),
                kind: PackKind::Local,
                updated_at: "2026-01-01T00:00:00Z".into(),
                source_path: Some("/tmp/old".into()),
                transfer: Some("copy".into()),
                imported_at: Some("2026-01-01T00:00:00Z".into()),
                url: None,
                checkout: None,
                commit: None,
                skills_root: None,
                cloned_at: None,
                last_pull_error: None,
                pin: None,
            },
        )
        .unwrap();

        rename_pack(&store, "old", "new").unwrap();

        assert!(store.skill_dir("new/deploy").is_dir());
        assert!(!store.skill_dir("old").exists());
        assert!(pack_registry_file(&store, "new").is_file());
        assert!(!pack_registry_file(&store, "old").exists());
        let renamed = crate::store::packs::registry::read_pack(&store, "new").unwrap();
        assert_eq!(renamed.name, "new");
        assert_ne!(renamed.updated_at, "2026-01-01T00:00:00Z");
    }
}
