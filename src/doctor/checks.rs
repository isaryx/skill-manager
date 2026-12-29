use std::collections::HashSet;
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::adapters::get_adapter;
use crate::db::{list_skills, open_index_readonly};
use crate::error::SkmError;
use crate::progress::display_path;
use crate::resolver::{placement_name_is_disambiguated, resolve, ResolveError};
use crate::setup::{target_dirs_for_setup, SelectedSetup};
#[cfg(test)]
use crate::store::discover_skill_ids;
use crate::store::extends::{flatten_skill_ids, load_merged_flattened_profile};
use crate::store::profiles::{list_profiles, load_profile};
#[cfg(test)]
use crate::store::skills::list_enabled_pool_ids;
use crate::store::skills::read_disabled_ids;
use crate::store::validate::{inspect_store_path, StoreState};
use crate::store::{has_skill_meta, StorePaths};
use crate::sync::{
    is_foreign_occupant, resolve_link_target, tracked_paths, walk_store_owned_symlinks,
};
use crate::util::{is_path_inside, is_skill_bundle_in, is_skill_dir, path_to_store_skill_id};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warn,
    Info,
}

#[derive(Debug, Clone, Serialize)]
pub struct Issue {
    pub code: &'static str,
    pub severity: Severity,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
    /// Flat agent placement name when the issue is about wiring, not a store skill id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placement: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Set on issues that belong to one target agent's skills directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recorded_commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_commit: Option<String>,
}

impl Issue {
    pub(crate) fn error_msg(code: &'static str, message: impl Into<String>) -> Self {
        Self::error(code, message)
    }

    fn error(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            profile: None,
            skill: None,
            placement: None,
            path: None,
            agent: None,
            recorded_commit: None,
            current_commit: None,
        }
    }

    fn warn(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Warn,
            message: message.into(),
            profile: None,
            skill: None,
            placement: None,
            path: None,
            agent: None,
            recorded_commit: None,
            current_commit: None,
        }
    }

    fn info(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Info,
            message: message.into(),
            profile: None,
            skill: None,
            placement: None,
            path: None,
            agent: None,
            recorded_commit: None,
            current_commit: None,
        }
    }

    fn with_profile(mut self, profile: impl Into<String>) -> Self {
        self.profile = Some(profile.into());
        self
    }

    fn with_skill(mut self, skill: impl Into<String>) -> Self {
        self.skill = Some(skill.into());
        self
    }

    fn with_placement(mut self, placement: impl Into<String>) -> Self {
        self.placement = Some(placement.into());
        self
    }

    fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    fn with_agent(mut self, agent: impl Into<String>) -> Self {
        self.agent = Some(agent.into());
        self
    }

    fn with_commits(mut self, recorded: impl Into<String>, current: impl Into<String>) -> Self {
        self.recorded_commit = Some(recorded.into());
        self.current_commit = Some(current.into());
        self
    }
}

pub fn check_store(store: &StorePaths) -> Vec<Issue> {
    match inspect_store_path(store.root()) {
        Ok(StoreState::Absent) => vec![Issue::error(
            "store.missing",
            "skill store is not initialized; run `skm init`",
        )],
        Ok(StoreState::Invalid(message)) => vec![Issue::error(
            "store.invalid",
            format!(
                "invalid skill store at {}: {message}",
                store.root().display()
            ),
        )
        .with_path(display_path(store.root()))],
        Ok(StoreState::Valid) => Vec::new(),
        Err(err) => vec![Issue::error("store.invalid", err.to_string())],
    }
}

#[cfg(test)]
pub fn check_index(store: &StorePaths) -> Result<Vec<Issue>, SkmError> {
    let enabled_on_disk: HashSet<String> = list_enabled_pool_ids(store)?.into_iter().collect();
    check_index_enabled(store, &enabled_on_disk)
}

pub(crate) fn check_index_with(
    store: &StorePaths,
    skill_ids: &HashSet<String>,
    disabled: &HashSet<String>,
) -> Result<Vec<Issue>, SkmError> {
    let enabled_on_disk: HashSet<String> = skill_ids
        .iter()
        .filter(|id| !disabled.contains(*id))
        .cloned()
        .collect();
    check_index_enabled(store, &enabled_on_disk)
}

fn check_index_enabled(
    store: &StorePaths,
    enabled_on_disk: &HashSet<String>,
) -> Result<Vec<Issue>, SkmError> {
    let mut issues = Vec::new();

    if !store.index_db().is_file() {
        if !enabled_on_disk.is_empty() {
            issues.push(Issue::warn(
                "index.stale",
                format!(
                    "index database is missing; {} skills found on disk (run `skm scan`)",
                    enabled_on_disk.len()
                ),
            ));
        }
        return Ok(issues);
    }

    let conn = match open_index_readonly(store) {
        Ok(conn) => conn,
        Err(err) => {
            issues.push(Issue::warn(
                "index.stale",
                format!("index could not be opened: {} (run `skm scan`)", err.leaf()),
            ));
            return Ok(issues);
        }
    };
    let index_ids: HashSet<String> = match list_skills(&conn) {
        Ok(rows) => rows.into_iter().map(|row| row.id).collect(),
        Err(err) => {
            issues.push(Issue::warn(
                "index.stale",
                format!("index schema is outdated: {} (run `skm scan`)", err.leaf()),
            ));
            return Ok(issues);
        }
    };

    if index_ids != *enabled_on_disk {
        let missing = enabled_on_disk.difference(&index_ids).count();
        let extra = index_ids.difference(enabled_on_disk).count();
        issues.push(Issue::warn(
            "index.stale",
            format!(
                "index out of sync ({} indexed, {} on disk; {} missing, {} extra; run `skm scan`)",
                index_ids.len(),
                enabled_on_disk.len(),
                missing,
                extra
            ),
        ));
    }

    Ok(issues)
}

pub fn check_skills_on_disk(store: &StorePaths) -> Result<Vec<Issue>, SkmError> {
    let mut issues = Vec::new();
    let store_root = store.root();

    if !store_root.is_dir() {
        return Ok(issues);
    }

    walk_candidate_skill_dirs(store_root, store_root, &mut issues)?;
    Ok(issues)
}

fn walk_candidate_skill_dirs(
    store_root: &Path,
    dir: &Path,
    issues: &mut Vec<Issue>,
) -> Result<(), SkmError> {
    if dir.file_name().and_then(|n| n.to_str()) == Some(".skm") {
        return Ok(());
    }

    if !dir.is_dir() {
        return Ok(());
    }

    // Subdirectories inside a valid skill (e.g. agents/, scripts/) are not skill roots.
    if dir != store_root && is_skill_dir(dir) {
        return Ok(());
    }

    if dir != store_root && !is_skill_bundle_in(dir, store_root) && dir_has_content(dir)? {
        if let Some(id) = path_to_store_skill_id(store_root, dir) {
            issues.push(
                Issue::warn(
                    "skill.missing_skill_md",
                    format!("skill directory `{id}` has no SKILL.md"),
                )
                .with_skill(id)
                .with_path(display_path(dir)),
            );
        }
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            walk_candidate_skill_dirs(store_root, &entry.path(), issues)?;
        }
    }

    Ok(())
}

fn dir_has_content(dir: &Path) -> Result<bool, SkmError> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".skm" {
            continue;
        }
        return Ok(true);
    }
    Ok(false)
}

/// Meta is known when it matches a skill id or a bundle root for nested skills.
fn is_known_meta(meta_id: &str, skill_ids: &HashSet<String>) -> bool {
    if skill_ids.contains(meta_id) {
        return true;
    }
    let prefix = format!("{meta_id}/");
    skill_ids.iter().any(|id| id.starts_with(&prefix))
}

#[cfg(test)]
pub fn check_meta(store: &StorePaths) -> Result<Vec<Issue>, SkmError> {
    let skill_ids: HashSet<String> = discover_skill_ids(store)?.into_iter().collect();
    check_meta_with(store, &skill_ids)
}

pub(crate) fn check_meta_with(
    store: &StorePaths,
    skill_ids: &HashSet<String>,
) -> Result<Vec<Issue>, SkmError> {
    let mut issues = Vec::new();

    for id in skill_ids {
        if !has_skill_meta(store, id) {
            issues.push(
                Issue::info(
                    "meta.missing",
                    format!(
                        "skill `{id}` has no metadata file (run `skm scan` to adopt on-disk skills)"
                    ),
                )
                .with_skill(id.clone()),
            );
        }
    }

    let meta_dir = store.meta_dir();
    if meta_dir.is_dir() {
        for entry in fs::read_dir(&meta_dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("toml") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if is_known_meta(stem, skill_ids) {
                continue;
            }
            issues.push(
                Issue::warn(
                    "meta.orphan",
                    format!("metadata file `{stem}.toml` has no matching skill directory"),
                )
                .with_skill(stem.to_string())
                .with_path(display_path(&path)),
            );
        }
    }

    Ok(issues)
}

#[cfg(test)]
pub fn check_profiles(store: &StorePaths) -> Result<Vec<Issue>, SkmError> {
    let on_disk: HashSet<String> = discover_skill_ids(store)?.into_iter().collect();
    let disabled = read_disabled_ids(store)?;
    check_profiles_with(store, &on_disk, &disabled)
}

pub(crate) fn check_profiles_with(
    store: &StorePaths,
    on_disk: &HashSet<String>,
    disabled: &HashSet<String>,
) -> Result<Vec<Issue>, SkmError> {
    let mut issues = Vec::new();

    for name in list_profiles(store)? {
        let profile = match load_profile(store, &name) {
            Ok(profile) => profile,
            Err(err) => {
                issues.push(
                    Issue::error(
                        "profile.invalid",
                        format!("profile `{name}` could not be loaded: {}", err.leaf()),
                    )
                    .with_profile(&name),
                );
                continue;
            }
        };

        // Doctor reports rather than aborts, so a broken graph becomes an issue, not an error.
        // It also means `profile.empty` below can only be judged when flattening succeeded.
        let flat = match flatten_skill_ids(store, &name) {
            Ok(flat) => Some(flat),
            Err(err) => {
                issues.push(
                    Issue::error(
                        "profile.extend_broken",
                        format!("profile `{name}`: {}", err.leaf()),
                    )
                    .with_profile(&name),
                );
                None
            }
        };

        // Emptiness is a property of the resolved set: a profile that only extends others has
        // no skills of its own and is still perfectly usable.
        if flat.as_ref().is_some_and(|flat| flat.is_empty()) {
            issues.push(
                Issue::warn(
                    "profile.empty",
                    format!("profile `{name}` contains no skills"),
                )
                .with_profile(&name),
            );
        }

        for entry in &profile.skill {
            let id = &entry.id;
            if !on_disk.contains(id) {
                issues.push(
                    Issue::error(
                        "profile.missing_ref",
                        format!("profile `{name}` references missing skill `{id}`"),
                    )
                    .with_profile(&name)
                    .with_skill(id.clone()),
                );
            } else if disabled.contains(id) {
                issues.push(
                    Issue::info(
                        "profile.disabled_ref",
                        format!("profile `{name}` includes disabled skill `{id}`"),
                    )
                    .with_profile(&name)
                    .with_skill(id.clone()),
                );
            }
        }
    }

    Ok(issues)
}

pub fn check_config(store: &StorePaths, selected: &SelectedSetup) -> Vec<Issue> {
    let mut issues = Vec::new();

    if selected.setup.placement.agents.is_empty() {
        issues.push(Issue::error(
            "config.no_agents",
            "config lists no target agents; run `skm use-agents` or `skm add-agent <agent>`",
        ));
    }

    for agent in &selected.setup.placement.agents {
        if get_adapter(agent).is_err() {
            issues.push(
                Issue::error(
                    "config.unknown_agent",
                    format!("unknown agent `{agent}` in config"),
                )
                .with_agent(agent),
            );
        }
    }

    for name in &selected.setup.profile.active {
        if crate::util::validate_profile_name(name).is_err() || !store.profile_file(name).is_file()
        {
            issues.push(
                Issue::error(
                    "config.active_profile_not_found",
                    format!(
                        "active profile `{}` not found in store; run `skm profile ls` or \
                         `skm add-profile <profile>`",
                        crate::progress::sanitize_text(name)
                    ),
                )
                .with_profile(name),
            );
        }
    }

    if selected.setup.profile.active.is_empty() {
        issues.push(Issue::info(
            "config.no_active_profile",
            "no active profiles; run `skm use-profiles` or `skm add-profile <profile>`",
        ));
    }

    issues
}

pub fn check_links(
    store: &StorePaths,
    selected: &SelectedSetup,
    active_profiles: &[String],
) -> Result<Vec<Issue>, SkmError> {
    let mut issues = Vec::new();

    let active_label = active_profiles.join(", ");
    let disabled = read_disabled_ids(store)?;
    let placements = match load_merged_flattened_profile(store, active_profiles) {
        Ok(profile) => match resolve(&profile, store, &disabled) {
            Ok(placements) => placements,
            Err(ResolveError::Conflict(name)) => {
                issues.push(
                    Issue::error(
                        "profile.resolve_conflict",
                        format!(
                            "active profile `{active_label}` has resolve conflict for `{name}`; \
                             run `skm profile show` to see which skills collide"
                        ),
                    )
                    .with_profile(&active_label)
                    .with_placement(name),
                );
                Vec::new()
            }
            Err(ResolveError::NotFound(_)) | Err(ResolveError::EmptyProfile) => Vec::new(),
            Err(ResolveError::EscapesStore(id)) => {
                issues.push(
                    Issue::error(
                        "skill.symlink_in_tree",
                        format!(
                            "active profile `{active_label}` references skill `{id}` whose path escapes the store"
                        ),
                    )
                    .with_profile(&active_label)
                    .with_skill(id),
                );
                Vec::new()
            }
        },
        Err(_) => Vec::new(),
    };

    for placement in &placements {
        if placement_name_is_disambiguated(&placement.store_id, &placement.name) {
            issues.push(
                Issue::info(
                    "profile.disambiguated_placement",
                    format!(
                        "skill `{store_id}` is wired as `{name}` because another active skill \
                         shares its leaf name",
                        store_id = placement.store_id,
                        name = placement.name,
                    ),
                )
                .with_skill(&placement.store_id)
                .with_placement(&placement.name)
                .with_profile(&active_label),
            );
        }
    }

    let desired_map: std::collections::HashMap<&str, &Path> = placements
        .iter()
        .map(|p| (p.name.as_str(), p.source.as_path()))
        .collect();
    let store_root = store.canonical_root();

    // Links are collected across every agent so the tracked-file check below costs one `git
    // ls-files` for the whole project rather than one per agent.
    let mut owned_links = Vec::new();

    for target in target_dirs_for_setup(selected)? {
        if !target.dir.is_dir() {
            continue;
        }
        let agent = target.agent.as_str();

        for placement in &placements {
            let link_path = target.dir.join(&placement.name);
            if is_foreign_occupant(&link_path, &store_root) {
                issues.push(
                    Issue::info(
                        "link.conflict",
                        format!(
                            "skill `{name}` in profile is conflicted by a non-skm entry in \
                             {agent}'s skills directory",
                            name = placement.name
                        ),
                    )
                    .with_skill(&placement.store_id)
                    .with_profile(&active_label)
                    .with_path(display_path(&link_path))
                    .with_agent(agent),
                );
            }
        }

        walk_store_owned_symlinks(&target.dir, &store_root, |path, rel| {
            owned_links.push(path.to_path_buf());
            let Some(resolved) = resolve_link_target(path) else {
                issues.push(
                    Issue::warn(
                        "link.broken",
                        format!("broken symlink `{rel}` in {agent}'s skills directory"),
                    )
                    .with_path(display_path(path))
                    .with_agent(agent),
                );
                return Ok(());
            };

            if !is_path_inside(&store_root, &resolved) {
                issues.push(
                    Issue::warn(
                        "link.stale",
                        format!("symlink `{rel}` points outside the skill store"),
                    )
                    .with_path(display_path(path))
                    .with_agent(agent),
                );
                return Ok(());
            }

            match desired_map.get(rel.as_str()) {
                Some(want) => {
                    if let Ok(want_canon) = want.canonicalize() {
                        if resolved != want_canon {
                            issues.push(
                                Issue::warn(
                                    "link.stale",
                                    format!(
                                        "symlink `{rel}` in {agent}'s skills directory points to the wrong skill (run `skm sync`)"
                                    ),
                                )
                                .with_path(display_path(path))
                                .with_agent(agent),
                            );
                        }
                    }
                }
                None => {
                    if !placements.is_empty() {
                        issues.push(
                            Issue::info(
                                "link.extra",
                                format!("symlink `{rel}` is not in the active profiles"),
                            )
                            .with_path(display_path(path))
                            .with_agent(agent),
                        );
                    }
                }
            }

            Ok(())
        })?;
    }

    if selected.setup.placement.ignore_links {
        for path in tracked_paths(&selected.project_root, &owned_links) {
            let relative = path
                .strip_prefix(&selected.project_root)
                .unwrap_or(&path)
                .to_string_lossy();
            let quoted = shell_quote_path(&relative);
            issues.push(
                Issue::warn(
                    "link.tracked",
                    format!(
                        "store-owned skill link `{relative}` is tracked; run `git rm --cached -- {quoted}`"
                    ),
                )
                .with_path(display_path(&path)),
            );
        }
    }

    Ok(issues)
}

fn shell_quote_path(path: &str) -> String {
    if path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '+' | '@'))
    {
        return path.to_string();
    }
    format!("'{}'", path.replace('\'', "'\\''"))
}

pub fn check_remotes(store: &StorePaths) -> Result<Vec<Issue>, SkmError> {
    use crate::store::remote::paths::safe_checkout_path;
    use crate::store::remote::registry::list_repos;

    let mut issues = Vec::new();
    for reg in list_repos(store)? {
        let checkout = match safe_checkout_path(store, &reg) {
            Ok(checkout) => checkout,
            Err(err) => {
                issues.push(
                    Issue::error(
                        "remote.checkout_invalid",
                        format!(
                            "registered remote `{}` has invalid checkout: {}",
                            reg.name,
                            err.leaf()
                        ),
                    )
                    .with_skill(reg.name.clone()),
                );
                continue;
            }
        };
        let checkout = checkout.canonicalize().unwrap_or(checkout);
        if !checkout.is_dir() {
            issues.push(
                Issue::error(
                    "remote.checkout_missing",
                    format!(
                        "registered remote `{}` has no checkout at {}",
                        reg.name,
                        display_path(&checkout)
                    ),
                )
                .with_path(display_path(&checkout)),
            );
            continue;
        }

        if let Some(err) = &reg.last_pull_error {
            issues.push(
                Issue::warn(
                    "remote.pull_failed",
                    format!("last pull failed for `{}`: {err}", reg.name),
                )
                .with_skill(reg.name.clone()),
            );
        }

        use crate::store::read_skill_meta;
        use crate::store::remote::git::path_last_commit;
        use crate::store::remote::link::collect_repo_library_links;
        let library_links = collect_repo_library_links(store, &reg.name)?;
        if library_links.is_empty() {
            issues.push(
                Issue::info(
                    "remote.no_skills",
                    format!(
                        "registered remote `{}` has no skills in the library",
                        reg.name
                    ),
                )
                .with_skill(reg.name.clone()),
            );
        }

        for id in library_links {
            let link = store.skill_dir(&id);
            if link.is_symlink() && !link.exists() {
                issues.push(
                    Issue::warn(
                        "remote.library_broken",
                        format!("library symlink for `{id}` does not resolve"),
                    )
                    .with_skill(id)
                    .with_path(display_path(&link)),
                );
                continue;
            }
            if !link.is_symlink() {
                continue;
            }
            let target = fs::read_link(&link)?;
            let skill_path = if target.is_absolute() {
                target
            } else {
                link.parent().unwrap_or(store.root()).join(target)
            };
            let skill_path = fs::canonicalize(&skill_path).unwrap_or(skill_path);
            if !skill_path.starts_with(&checkout) {
                continue;
            }
            let meta = match read_skill_meta(store, &id) {
                Ok(meta) => meta,
                Err(err) => {
                    issues.push(
                        Issue::warn(
                            "remote.sync_meta_invalid",
                            format!(
                                "remote skill `{id}` metadata could not be read: {}",
                                err.leaf()
                            ),
                        )
                        .with_skill(id.clone()),
                    );
                    continue;
                }
            };
            let Some(meta) = meta else {
                issues.push(
                    Issue::info(
                        "remote.sync_meta_missing",
                        format!(
                            "remote skill `{id}` has no per-skill sync metadata; run `skm pack pull` or `skm sync`"
                        ),
                    )
                    .with_skill(id.clone()),
                );
                continue;
            };
            if meta.source_type != "remote" {
                continue;
            }
            let recorded = match &meta.commit {
                Some(commit) => commit.clone(),
                None => {
                    issues.push(
                        Issue::info(
                            "remote.sync_meta_missing",
                            format!(
                                "remote skill `{id}` has no recorded commit; run `skm pack pull` or `skm sync`"
                            ),
                        )
                        .with_skill(id.clone()),
                    );
                    continue;
                }
            };
            let current = match path_last_commit(&checkout, &skill_path) {
                Ok(current) => current,
                Err(err) => {
                    issues.push(
                        Issue::warn(
                            "remote.git_error",
                            format!("could not inspect git history for `{id}`: {}", err.leaf()),
                        )
                        .with_skill(id.clone()),
                    );
                    continue;
                }
            };
            if recorded != current {
                issues.push(
                    Issue::warn(
                        "remote.stale",
                        format!(
                            "remote skill `{id}` changed in checkout since last sync (recorded {}, current {})",
                            recorded.chars().take(7).collect::<String>(),
                            current.chars().take(7).collect::<String>(),
                        ),
                    )
                    .with_skill(id.clone())
                    .with_commits(recorded, current),
                );
            }
        }
    }

    Ok(issues)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::init_store_layout;
    use tempfile::TempDir;

    #[test]
    fn check_store_missing() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        let issues = check_store(&store);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "store.missing");
    }

    #[test]
    fn check_profile_missing_ref() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let profiles_dir = store.profiles_dir();
        fs::write(
            profiles_dir.join("work.toml"),
            "[[skill]]\nid = \"missing\"\n",
        )
        .unwrap();

        let issues = check_profiles(&store).unwrap();
        assert!(issues.iter().any(|i| i.code == "profile.missing_ref"));
    }

    #[test]
    fn check_meta_accepts_bundle_level_meta() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let eng = store.root().join("engineering/tdd");
        fs::create_dir_all(&eng).unwrap();
        fs::write(eng.join("SKILL.md"), "# tdd").unwrap();
        fs::write(store.meta_file("engineering"), "version = 1\n").unwrap();

        let issues = check_meta(&store).unwrap();
        assert!(!issues.iter().any(|i| i.code == "meta.orphan"));
        assert!(!issues.iter().any(|i| i.code == "meta.missing"));
    }

    #[test]
    fn check_skills_ignores_internal_skill_subdirs() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let skill = store.root().join("engineering/tdd");
        fs::create_dir_all(skill.join("agents")).unwrap();
        fs::write(skill.join("SKILL.md"), "# tdd").unwrap();
        fs::write(skill.join("agents/prompt.md"), "prompt").unwrap();

        let issues = check_skills_on_disk(&store).unwrap();
        assert!(!issues.iter().any(|i| i.code == "skill.missing_skill_md"));
    }

    #[test]
    fn check_skills_flags_incomplete_top_level_dir() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let broken = store.root().join("broken");
        fs::create_dir_all(&broken).unwrap();
        fs::write(broken.join("README.md"), "oops").unwrap();

        let issues = check_skills_on_disk(&store).unwrap();
        assert!(issues.iter().any(|i| i.code == "skill.missing_skill_md"));
    }

    #[test]
    fn check_skills_does_not_flag_deeply_nested_valid_skill_dirs() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let skill = store.root().join("vendor/team/tdd");
        fs::create_dir_all(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "# tdd").unwrap();

        let issues = check_skills_on_disk(&store).unwrap();
        assert!(
            !issues.iter().any(|i| i.code == "skill.missing_skill_md"),
            "a valid 3-level nested skill should not trigger false skill.missing_skill_md warnings, got {issues:?}"
        );
    }

    #[test]
    fn check_store_invalid_when_skm_is_a_file() {
        let tmp = TempDir::new().unwrap();
        fs::write(tmp.path().join(".skm"), "not a directory").unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        let issues = check_store(&store);
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].code, "store.invalid");
    }

    #[test]
    fn check_meta_reports_orphan_meta_file() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();
        fs::write(store.meta_file("ghost"), "version = 1\n").unwrap();

        let issues = check_meta(&store).unwrap();
        assert!(issues.iter().any(|i| i.code == "meta.orphan"));
    }

    #[test]
    fn check_profiles_reports_empty_profile() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();
        crate::store::profiles::ensure_profile(&store, "empty").unwrap();

        let issues = check_profiles(&store).unwrap();
        assert!(issues.iter().any(|i| i.code == "profile.empty"));
    }

    #[test]
    fn check_profiles_reports_disabled_ref() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();
        let dir = store.skill_dir("docx");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "# docx").unwrap();
        crate::store::skills::write_disabled_ids(&store, &["docx".to_string()]).unwrap();
        crate::store::profiles::create_profile(&store, "work", &["docx".to_string()]).unwrap();

        let issues = check_profiles(&store).unwrap();
        assert!(issues.iter().any(|i| i.code == "profile.disabled_ref"));
    }

    /// A `SelectedSetup` for `agents`, rooted at `root`.
    fn selected_setup_for(root: &Path, agents: &[&str]) -> SelectedSetup {
        let agents: Vec<String> = agents.iter().map(|agent| agent.to_string()).collect();
        SelectedSetup {
            path: root.join(".skm.toml"),
            setup: crate::config::default_setup(&agents),
            level: crate::adapters::SetupLevel::Project,
            project_root: root.to_path_buf(),
        }
    }

    #[test]
    fn check_config_unknown_agent() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        let selected = selected_setup_for(tmp.path(), &["windsurf"]);
        let issues = check_config(&store, &selected);
        assert!(issues.iter().any(|i| i.code == "config.unknown_agent"));
    }

    #[test]
    fn check_config_reports_each_unknown_agent_with_its_name() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        let selected = selected_setup_for(tmp.path(), &["claude-code", "windsurf", "zed"]);
        let issues = check_config(&store, &selected);
        let unknown: Vec<&str> = issues
            .iter()
            .filter(|issue| issue.code == "config.unknown_agent")
            .map(|issue| issue.agent.as_deref().unwrap())
            .collect();
        assert_eq!(unknown, vec!["windsurf", "zed"]);
    }

    #[test]
    fn check_config_reports_empty_agent_list() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        let selected = selected_setup_for(tmp.path(), &[]);
        let issues = check_config(&store, &selected);
        assert!(issues.iter().any(|i| i.code == "config.no_agents"));
    }

    #[test]
    fn check_index_detects_identity_drift_with_unchanged_count() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let old_dir = store.skill_dir("old");
        fs::create_dir_all(&old_dir).unwrap();
        fs::write(old_dir.join("SKILL.md"), "# old").unwrap();
        crate::db::rebuild_from_store(&store).unwrap();

        // Swap "old" for "new" on disk without rebuilding the index: the skill count
        // stays at 1, but the index still lists the now-removed "old" skill.
        fs::remove_dir_all(&old_dir).unwrap();
        let new_dir = store.skill_dir("new");
        fs::create_dir_all(&new_dir).unwrap();
        fs::write(new_dir.join("SKILL.md"), "# new").unwrap();

        let issues = check_index(&store).unwrap();
        assert!(
            issues.iter().any(|i| i.code == "index.stale"),
            "expected index.stale even though the skill count is unchanged (1 -> 1), because the index's identity no longer matches disk"
        );
    }

    #[test]
    fn check_links_reports_resolve_conflict_with_placement_field() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        for id in ["team/tdd", "other/tdd", "team__tdd"] {
            let dir = store.skill_dir(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("SKILL.md"), "# tdd").unwrap();
        }
        crate::store::profiles::create_profile(
            &store,
            "work",
            &[
                "team/tdd".to_string(),
                "other/tdd".to_string(),
                "team__tdd".to_string(),
            ],
        )
        .unwrap();

        let mut selected = selected_setup_for(tmp.path(), &["claude-code"]);
        selected.setup.profile.active = vec!["work".to_string()];

        let issues = check_links(&store, &selected, &["work".to_string()]).unwrap();
        let conflict = issues
            .iter()
            .find(|issue| issue.code == "profile.resolve_conflict")
            .expect("expected profile.resolve_conflict");
        assert_eq!(conflict.placement.as_deref(), Some("team__tdd"));
        assert!(conflict.skill.is_none());
    }

    #[test]
    fn check_links_reports_disambiguated_placements() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        for id in ["my-team/code-review", "engineering/code-review"] {
            let dir = store.skill_dir(id);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("SKILL.md"), "# review").unwrap();
        }
        crate::store::profiles::create_profile(
            &store,
            "work",
            &[
                "my-team/code-review".to_string(),
                "engineering/code-review".to_string(),
            ],
        )
        .unwrap();

        let mut selected = selected_setup_for(tmp.path(), &["claude-code"]);
        selected.setup.profile.active = vec!["work".to_string()];

        let issues = check_links(&store, &selected, &["work".to_string()]).unwrap();
        let disambiguated = issues
            .iter()
            .filter(|issue| issue.code == "profile.disambiguated_placement")
            .collect::<Vec<_>>();
        assert_eq!(disambiguated.len(), 2);
        assert!(disambiguated
            .iter()
            .any(|issue| issue.placement.as_deref() == Some("my-team__code-review")));
        assert!(disambiguated
            .iter()
            .any(|issue| issue.placement.as_deref() == Some("engineering__code-review")));
    }

    #[cfg(unix)]
    #[test]
    fn check_skills_on_disk_accepts_remote_pack_symlink_into_skm_remotes() {
        let tmp = TempDir::new().unwrap();
        let store = StorePaths::new(tmp.path().to_path_buf());
        init_store_layout(&store).unwrap();

        let remote_skill = store.skm_dir().join("remotes/owner/repo/skills/deploy");
        fs::create_dir_all(&remote_skill).unwrap();
        fs::write(remote_skill.join("SKILL.md"), "# deploy").unwrap();

        let pack_dir = store.skill_dir("team");
        fs::create_dir_all(&pack_dir).unwrap();
        std::os::unix::fs::symlink(&remote_skill, pack_dir.join("deploy")).unwrap();

        let issues = check_skills_on_disk(&store).unwrap();
        assert!(
            issues.is_empty(),
            "remote pack dir containing symlink into .skm/remotes should not warn: {issues:?}"
        );
    }
}
