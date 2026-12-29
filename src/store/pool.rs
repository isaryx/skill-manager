use std::fs;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::config::{PackKind, SkillMeta};
use crate::db::rebuild_from_store;
use crate::error::SkmError;
use crate::store::packs::registry::{new_local_pack, read_pack, resolve_pack_name, write_pack};
use crate::store::{discover_skill_ids, write_meta, StorePaths};
use crate::util::{
    copy_dir_all, ensure_no_symlinks, hash_directory, is_skill_dir, is_skill_tree,
    skill_id::qualify_skill_id, validate_store_entry_name,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferMode {
    Copy,
    Move,
}

pub fn add_skill(
    store: &StorePaths,
    source: &Path,
    mode: TransferMode,
    as_name: Option<&str>,
    pack: Option<&str>,
) -> Result<String, SkmError> {
    store.ensure_initialized()?;

    if !is_skill_dir(source) {
        return Err(SkmError::NotASkillDir(source.to_path_buf()));
    }

    let name = match as_name {
        Some(n) => n.to_string(),
        None => source
            .file_name()
            .ok_or_else(|| SkmError::NotASkillDir(source.to_path_buf()))?
            .to_string_lossy()
            .into_owned(),
    };

    validate_store_entry_name(&name)?;
    let source_path = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());

    let pack_name = if let Some(requested) = pack {
        Some(resolve_pack_name(
            store,
            PackKind::Local,
            source_path.to_string_lossy().as_ref(),
            requested,
            Some(requested),
        )?)
    } else {
        None
    };

    let store_id = match &pack_name {
        Some(pack) => qualify_skill_id(pack, &name)?,
        None => name,
    };

    let dest = store.skill_dir(&store_id);
    if dest.symlink_metadata().is_ok() {
        return Err(SkmError::DestinationExists(dest));
    }

    match mode {
        TransferMode::Copy => {
            if let Err(err) = copy_dir_all(source, &dest) {
                let _ = fs::remove_dir_all(&dest);
                return Err(err);
            }
        }
        TransferMode::Move => {
            ensure_no_symlinks(source)?;
            move_dir_with_exdev_fallback(source, &dest)?;
        }
    }

    let finalize = (|| -> Result<(), SkmError> {
        write_skill_meta(
            store,
            crate::store::meta_owner_id(&store_id),
            &source_path,
            &dest,
            mode,
            pack_name.as_deref(),
        )?;

        if let Some(pack) = &pack_name {
            register_local_pack_if_missing(store, pack, &source_path, mode)?;
        }

        rebuild_from_store(store)?;
        Ok(())
    })();

    if let Err(err) = finalize {
        match mode {
            TransferMode::Copy => {
                let _ = fs::remove_dir_all(&dest);
            }
            TransferMode::Move => {
                let _ = move_dir_with_exdev_fallback(&dest, source);
            }
        }
        return Err(err);
    }
    Ok(store_id)
}

/// Import a skill bundle as one tree under `$SKM_STORE/<pack>/`.
pub fn add_skill_tree(
    store: &StorePaths,
    source: &Path,
    mode: TransferMode,
    pack: Option<&str>,
) -> Result<Vec<String>, SkmError> {
    store.ensure_initialized()?;

    if !is_skill_tree(source) {
        return Err(SkmError::EmptySkillBundle(source.to_path_buf()));
    }

    let default_name = source
        .file_name()
        .ok_or_else(|| SkmError::NotASkillDir(source.to_path_buf()))?
        .to_string_lossy()
        .into_owned();

    let source_path = fs::canonicalize(source).unwrap_or_else(|_| source.to_path_buf());
    let source_hint = source_path.to_string_lossy();
    let pack_name = match pack {
        Some(name) => resolve_pack_name(store, PackKind::Local, &source_hint, name, Some(name))?,
        None => {
            validate_store_entry_name(&default_name)?;
            resolve_pack_name(store, PackKind::Local, &source_hint, &default_name, None)?
        }
    };

    let dest = store.skill_dir(&pack_name);
    if dest.symlink_metadata().is_ok() {
        return Err(SkmError::DestinationExists(dest));
    }

    match mode {
        TransferMode::Copy => {
            if let Err(err) = copy_dir_all(source, &dest) {
                let _ = fs::remove_dir_all(&dest);
                return Err(err);
            }
        }
        TransferMode::Move => {
            ensure_no_symlinks(source)?;
            move_dir_with_exdev_fallback(source, &dest)?;
        }
    }

    let finalize = (|| -> Result<Vec<String>, SkmError> {
        let meta = import_meta(&source_path, &dest, mode, true, Some(&pack_name))?;
        write_meta(
            store,
            crate::store::meta_owner_id(&pack_name),
            &toml::to_string_pretty(&meta)?,
        )?;

        register_local_pack_if_missing(store, &pack_name, &source_path, mode)?;

        rebuild_from_store(store)?;

        let prefix = format!("{pack_name}/");
        let skill_ids: Vec<String> = discover_skill_ids(store)?
            .into_iter()
            .filter(|id| id == &pack_name || id.starts_with(&prefix))
            .collect();

        if skill_ids.is_empty() {
            return Err(SkmError::EmptySkillBundle(source.to_path_buf()));
        }

        Ok(skill_ids)
    })();

    match finalize {
        Ok(skill_ids) => Ok(skill_ids),
        Err(err) => {
            match mode {
                TransferMode::Copy => {
                    let _ = fs::remove_dir_all(&dest);
                }
                TransferMode::Move => {
                    let _ = fs::rename(&dest, source);
                }
            }
            Err(err)
        }
    }
}

fn register_local_pack_if_missing(
    store: &StorePaths,
    pack_name: &str,
    source_path: &Path,
    mode: TransferMode,
) -> Result<(), SkmError> {
    let transfer = match mode {
        TransferMode::Copy => "copy",
        TransferMode::Move => "move",
    };
    if let Ok(mut reg) = read_pack(store, pack_name) {
        if reg.is_local() {
            reg.updated_at = Timestamp::now().to_string();
            write_pack(store, &reg)?;
        }
        return Ok(());
    }
    let reg = new_local_pack(
        pack_name,
        source_path.to_string_lossy(),
        transfer,
        Timestamp::now().to_string(),
    );
    write_pack(store, &reg)
}

fn import_meta(
    source_path: &Path,
    dest: &Path,
    mode: TransferMode,
    bundle: bool,
    pack: Option<&str>,
) -> Result<SkillMeta, SkmError> {
    Ok(SkillMeta {
        source_type: if bundle {
            "local-bundle".to_string()
        } else {
            "local".to_string()
        },
        path: source_path.to_string_lossy().into_owned(),
        hash: hash_directory(dest)?,
        imported_at: Timestamp::now().to_string(),
        transfer: match mode {
            TransferMode::Copy => "copy",
            TransferMode::Move => "move",
        }
        .to_string(),
        repo_name: pack.map(str::to_string),
        remote_url: None,
        commit: None,
        synced_at: None,
    })
}

fn write_skill_meta(
    store: &StorePaths,
    meta_id: &str,
    source_path: &Path,
    dest: &Path,
    mode: TransferMode,
    pack: Option<&str>,
) -> Result<(), SkmError> {
    let meta = import_meta(source_path, dest, mode, false, pack)?;
    let meta_content = toml::to_string_pretty(&meta)?;
    write_meta(store, meta_id, &meta_content)
}

#[derive(Debug, Clone)]
pub struct SkillRemoval {
    pub id: String,
    pub skill_ids: Vec<String>,
    pub remove_root: PathBuf,
}

pub fn plan_skill_removal(store: &StorePaths, id: &str) -> Result<SkillRemoval, SkmError> {
    store.ensure_initialized()?;
    crate::util::validate_store_skill_id(id)?;

    let all = discover_skill_ids(store)?;
    let prefix = format!("{id}/");
    let skill_ids: Vec<String> = all
        .iter()
        .filter(|skill_id| skill_id.as_str() == id || skill_id.starts_with(&prefix))
        .cloned()
        .collect();

    let remove_root = store.skill_dir(id);
    if skill_ids.is_empty() && !remove_root.is_dir() {
        return Err(SkmError::SkillNotFound(id.to_string()));
    }

    Ok(SkillRemoval {
        id: id.to_string(),
        skill_ids,
        remove_root,
    })
}

pub fn remove_skill(store: &StorePaths, plan: &SkillRemoval) -> Result<(), SkmError> {
    store.ensure_initialized()?;

    if plan
        .remove_root
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_symlink())
    {
        fs::remove_file(&plan.remove_root)?;
        prune_empty_parents(store.root(), &plan.remove_root);
    } else if plan.remove_root.is_dir() {
        fs::remove_dir_all(&plan.remove_root)?;
        prune_empty_parents(store.root(), &plan.remove_root);
    }

    for skill_id in &plan.skill_ids {
        let meta = store.meta_file(skill_id);
        if meta.is_file() {
            fs::remove_file(meta)?;
        }
    }
    let bundle_meta = store.meta_file(&plan.id);
    if bundle_meta.is_file() {
        fs::remove_file(bundle_meta)?;
    }

    // If removing the root of a registered local pack, drop its orphaned registry file too.
    if !plan.id.contains('/') {
        if let Ok(pack) = crate::store::packs::registry::read_pack(store, &plan.id) {
            if !pack.is_remote() {
                let _ = crate::store::packs::registry::delete_pack_registry(store, &plan.id);
            }
        }
    }

    let skill_set: std::collections::HashSet<&str> =
        plan.skill_ids.iter().map(String::as_str).collect();
    let prefix = format!("{}/", plan.id);
    let disabled = crate::store::skills::read_disabled_ids(store)?;
    let remaining: Vec<String> = disabled
        .into_iter()
        .filter(|disabled_id| {
            !skill_set.contains(disabled_id.as_str()) && !disabled_id.starts_with(&prefix)
        })
        .collect();
    crate::store::skills::write_disabled_ids(store, &remaining)?;

    rebuild_from_store(store)?;
    Ok(())
}

fn move_dir_with_exdev_fallback(from: &Path, to: &Path) -> Result<(), SkmError> {
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        #[cfg(unix)]
        Err(err) if err.raw_os_error() == Some(18) => {
            if let Err(copy_err) = copy_dir_all(from, to) {
                let _ = fs::remove_dir_all(to);
                return Err(copy_err);
            }
            fs::remove_dir_all(from)?;
            Ok(())
        }
        Err(err) => Err(SkmError::Io(err)),
    }
}

fn prune_empty_parents(store_root: &Path, removed: &Path) {
    let mut dir = removed.parent();
    while let Some(current) = dir {
        if current == store_root {
            break;
        }
        let is_empty = fs::read_dir(current)
            .ok()
            .is_some_and(|mut entries| entries.next().is_none());
        if is_empty {
            let _ = fs::remove_dir(current);
            dir = current.parent();
        } else {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::SkmError;
    use crate::store::packs::paths::pack_registry_file;
    use crate::store::{init_store_layout, StorePaths};
    use tempfile::TempDir;

    #[test]
    fn add_skill_tree_reports_root_skill_when_root_itself_is_a_skill() {
        let store_tmp = TempDir::new().unwrap();
        let store = StorePaths::new(store_tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let src_tmp = TempDir::new().unwrap();
        let src = src_tmp.path().join("parent");
        fs::create_dir_all(src.join("child")).unwrap();
        fs::write(src.join("SKILL.md"), "# parent").unwrap();
        fs::write(src.join("child/SKILL.md"), "# child").unwrap();

        let ids = add_skill_tree(&store, &src, TransferMode::Copy, None).unwrap();

        assert!(ids.contains(&"parent".to_string()));
        assert!(ids.contains(&"parent/child".to_string()));
        assert!(pack_registry_file(&store, "parent").is_file());
    }

    #[test]
    fn add_skill_rejects_existing_destination() {
        let store_tmp = TempDir::new().unwrap();
        let store = StorePaths::new(store_tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let src_tmp = TempDir::new().unwrap();
        let src = src_tmp.path().join("demo");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "# demo").unwrap();

        add_skill(&store, &src, TransferMode::Copy, None, None).unwrap();
        let err = add_skill(&store, &src, TransferMode::Copy, None, None).unwrap_err();
        assert!(matches!(err, SkmError::DestinationExists(_)));
    }

    #[test]
    fn pack_qualified_imports_coexist_for_same_leaf_name() {
        let store_tmp = TempDir::new().unwrap();
        let store = StorePaths::new(store_tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        for pack in ["agent-skills", "other-repo"] {
            let src_tmp = TempDir::new().unwrap();
            let src = src_tmp.path().join("deploy");
            fs::create_dir_all(&src).unwrap();
            fs::write(
                src.join("SKILL.md"),
                "---\nname: deploy\ndescription: Deploy skill used in repo-qualified import tests.\n---\n",
            )
            .unwrap();
            let id =
                add_skill(&store, &src, TransferMode::Copy, Some("deploy"), Some(pack)).unwrap();
            assert_eq!(id, format!("{pack}/deploy"));
        }

        let ids = discover_skill_ids(&store).unwrap();
        assert_eq!(
            ids,
            vec![
                "agent-skills/deploy".to_string(),
                "other-repo/deploy".to_string()
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn add_skill_move_rejects_symlink_in_skill_tree() {
        let store_tmp = TempDir::new().unwrap();
        let store = StorePaths::new(store_tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let src_tmp = TempDir::new().unwrap();
        let src = src_tmp.path().join("demo");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "# demo").unwrap();
        std::os::unix::fs::symlink(src_tmp.path().join("outside"), src.join("escape")).unwrap();

        let err = add_skill(&store, &src, TransferMode::Move, None, None).unwrap_err();
        assert!(matches!(err, SkmError::SymlinkInSkillTree(_)));
        assert!(src.is_dir(), "rejected move should leave source in place");
    }
}
