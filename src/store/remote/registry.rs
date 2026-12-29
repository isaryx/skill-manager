use crate::config::{PackKind, PackRegistration};
use crate::error::SkmError;
use crate::store::packs::registry::{list_remote_packs, read_pack, resolve_pack_name, write_pack};
use crate::store::StorePaths;

pub fn list_repos(store: &StorePaths) -> Result<Vec<PackRegistration>, SkmError> {
    list_remote_packs(store)
}

pub fn read_repo(store: &StorePaths, alias: &str) -> Result<PackRegistration, SkmError> {
    let pack = read_pack(store, alias)?;
    if !pack.is_remote() {
        return Err(SkmError::RepoNotFound(alias.to_string()));
    }
    Ok(pack)
}

pub fn write_repo(store: &StorePaths, reg: &PackRegistration) -> Result<(), SkmError> {
    if !reg.is_remote() {
        return Err(SkmError::Usage(format!(
            "cannot write remote registry for local pack `{}`",
            reg.name
        )));
    }
    write_pack(store, reg)
}

pub fn resolve_alias(
    store: &StorePaths,
    url: &str,
    default_alias: &str,
    name_override: Option<&str>,
) -> Result<String, SkmError> {
    resolve_pack_name(store, PackKind::Remote, url, default_alias, name_override)
}
