use std::env;
use std::io::{self, Write};
use std::path::Path;

use serde::Serialize;

use crate::error::SkmError;
use crate::progress;
use crate::setup::select_command_setup;
use crate::store::extends::load_merged_flattened_profile;
use crate::store::remote::list_repos;
use crate::store::remote::url::redact_url_userinfo;
use crate::store::StorePaths;
use crate::util::atomic_write;

pub const LOCKFILE_VERSION: u32 = 1;
pub const DEFAULT_LOCKFILE: &str = "skm.lock";

#[derive(Debug, Serialize)]
pub struct LockFile {
    pub version: u32,
    pub agents: Vec<String>,
    pub profiles: Vec<String>,
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub remote_pack: Vec<LockedRemotePack>,
}

#[derive(Debug, Serialize)]
pub struct LockedRemotePack {
    pub name: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills_root: Option<String>,
}

/// Write a reproducible lockfile capturing active agents, profiles, resolved skills, and remote
/// pack commits. Passing `"-"` writes TOML to stdout.
pub fn run_freeze(store: &StorePaths, output: &Path, force_user: bool) -> Result<(), SkmError> {
    store.ensure_initialized()?;
    let cwd = env::current_dir()?;
    let selected = select_command_setup(&cwd, force_user).map_err(|e| e.op("loading config"))?;

    let agents = selected.setup.placement.resolved_agents();
    let profiles = selected.setup.profile.active.clone();
    let mut skills: Vec<String> = if profiles.is_empty() {
        Vec::new()
    } else {
        load_merged_flattened_profile(store, &profiles)
            .map_err(|e| e.op("loading active profiles"))?
            .skill
            .into_iter()
            .map(|entry| entry.id)
            .collect()
    };
    skills.sort();
    skills.dedup();

    let mut remote_pack: Vec<LockedRemotePack> = list_repos(store)?
        .into_iter()
        .filter_map(|reg| {
            let url = reg.url.as_deref().map(redact_url_userinfo)?;
            Some(LockedRemotePack {
                name: reg.name,
                url,
                pin: reg.pin,
                commit: reg.commit,
                skills_root: reg.skills_root,
            })
        })
        .collect();
    remote_pack.sort_by(|a, b| a.name.cmp(&b.name));

    let lock = LockFile {
        version: LOCKFILE_VERSION,
        agents,
        profiles,
        skills,
        remote_pack,
    };

    let content = toml::to_string_pretty(&lock)?;
    if output.as_os_str() == "-" {
        let mut stdout = io::stdout().lock();
        if let Err(e) = stdout.write_all(content.as_bytes()) {
            if e.kind() != io::ErrorKind::BrokenPipe {
                return Err(SkmError::Io(e));
            }
        }
        return Ok(());
    }

    atomic_write(output, &content)?;
    progress::step(format!(
        "wrote lockfile to {}",
        progress::display_path(output)
    ));
    Ok(())
}
