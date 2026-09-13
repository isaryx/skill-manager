use std::io::{self, IsTerminal};
use std::path::Path;

use dialoguer::Input;

use crate::config::{PackKind, PackRegistration, PACK_VERSION};
use crate::error::SkmError;
use crate::progress;
use crate::store::packs::paths::{pack_registry_file, packs_dir};
use crate::store::remote::url::{normalize_url, suggest_alias};
use crate::store::StorePaths;
use crate::util::validate_store_entry_name;

pub fn list_packs(store: &StorePaths) -> Result<Vec<PackRegistration>, SkmError> {
    let dir = packs_dir(store);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }

    let mut packs = Vec::new();
    for entry in std::fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        packs.push(read_pack_file(&path)?);
    }
    packs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(packs)
}

pub fn list_remote_packs(store: &StorePaths) -> Result<Vec<PackRegistration>, SkmError> {
    Ok(list_packs(store)?
        .into_iter()
        .filter(|pack| pack.is_remote())
        .collect())
}

pub fn read_pack(store: &StorePaths, name: &str) -> Result<PackRegistration, SkmError> {
    let path = pack_registry_file(store, name);
    if !path.is_file() {
        return Err(SkmError::PackNotFound(name.to_string()));
    }
    read_pack_file(&path)
}

pub fn write_pack(store: &StorePaths, reg: &PackRegistration) -> Result<(), SkmError> {
    std::fs::create_dir_all(packs_dir(store))?;
    let content = toml::to_string_pretty(reg)?;
    std::fs::write(pack_registry_file(store, &reg.name), content)?;
    Ok(())
}

pub fn delete_pack_registry(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    let path = pack_registry_file(store, name);
    if path.is_file() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub fn find_remote_by_url(store: &StorePaths, url: &str) -> Result<Option<PackRegistration>, SkmError> {
    let needle = normalize_url(url);
    for pack in list_remote_packs(store)? {
        if let Some(pack_url) = &pack.url {
            if normalize_url(pack_url) == needle {
                return Ok(Some(pack));
            }
        }
    }
    Ok(None)
}

pub fn pack_name_in_use(store: &StorePaths, name: &str) -> Result<bool, SkmError> {
    if pack_registry_file(store, name).is_file() {
        return Ok(true);
    }
    Ok(store.skill_dir(name).exists())
}

pub fn occupant_label(store: &StorePaths, name: &str) -> Result<String, SkmError> {
    if let Ok(pack) = read_pack(store, name) {
        return Ok(match pack.kind {
            PackKind::Local => format!("local pack `{name}`"),
            PackKind::Remote => format!(
                "remote pack `{name}` ({})",
                pack.url.as_deref().unwrap_or("unknown url")
            ),
        });
    }
    if store.skill_dir(name).exists() {
        return Ok(format!("unpackaged store path `{name}/`"));
    }
    Ok(format!("name `{name}`"))
}

pub fn suggest_pack_name(kind: PackKind, source_hint: &str, basename: &str) -> String {
    match kind {
        PackKind::Remote => suggest_alias(source_hint, basename),
        PackKind::Local => format!("local-{basename}"),
    }
}

pub fn resolve_pack_name(
    store: &StorePaths,
    kind: PackKind,
    source_hint: &str,
    default_name: &str,
    name_override: Option<&str>,
) -> Result<String, SkmError> {
    let requested = name_override.unwrap_or(default_name);
    validate_store_entry_name(requested)?;

    if !pack_name_in_use(store, requested)? {
        return Ok(requested.to_string());
    }

    let suggestion = suggest_pack_name(kind, source_hint, default_name);
    validate_store_entry_name(&suggestion)?;

    if name_override.is_some() {
        let occupant = occupant_label(store, requested)?;
        return Err(SkmError::Usage(format!(
            "pack `{requested}` is already in use ({occupant}); try --pack {suggestion}"
        )));
    }

    progress::warn(format!("pack `{requested}` is already in use ({})", occupant_label(store, requested)?));
    progress::step(format!("suggested pack name: `{suggestion}`"));

    if !io::stdin().is_terminal() {
        return Err(SkmError::Usage(format!(
            "pack `{requested}` is already in use; pass --pack {suggestion}"
        )));
    }

    let chosen: String = Input::new()
        .with_prompt(format!("Pack name (default: {suggestion})"))
        .default(suggestion.clone())
        .validate_with(|input: &String| {
            validate_store_entry_name(input).map_err(|e| e.to_string())?;
            match pack_name_in_use(store, input) {
                Ok(in_use) if in_use => Err(format!("pack `{input}` is already in use")),
                Ok(_) => Ok(()),
                Err(err) => Err(err.to_string()),
            }
        })
        .interact_text()
        .map_err(|_| SkmError::SelectionCancelled)?;

    Ok(chosen)
}

pub fn new_local_pack(
    name: impl Into<String>,
    source_path: impl Into<String>,
    transfer: impl Into<String>,
    imported_at: impl Into<String>,
) -> PackRegistration {
    let now = chrono::Utc::now().to_rfc3339();
    PackRegistration {
        version: PACK_VERSION,
        name: name.into(),
        kind: PackKind::Local,
        updated_at: now.clone(),
        url: None,
        source_path: Some(source_path.into()),
        transfer: Some(transfer.into()),
        imported_at: Some(imported_at.into()),
        checkout: None,
        commit: None,
        skills_root: None,
        cloned_at: None,
        last_pull_error: None,
        pin: None,
    }
}

fn read_pack_file(path: &Path) -> Result<PackRegistration, SkmError> {
    let content = std::fs::read_to_string(path)?;
    let reg: PackRegistration = toml::from_str(&content).map_err(|e| SkmError::InvalidStore {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
        if stem != reg.name {
            return Err(SkmError::InvalidStore {
                path: path.to_path_buf(),
                message: format!(
                    "registry name `{}` does not match file `{stem}`",
                    reg.name
                ),
            });
        }
    }
    reg.validate(path)?;
    Ok(reg)
}
