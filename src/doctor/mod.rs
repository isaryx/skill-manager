mod checks;

use std::env;

use serde::Serialize;

use crate::error::SkmError;
use crate::progress::{display_path, step};
use crate::setup::select_setup_lenient;
use crate::store::StorePaths;

pub use checks::{Issue, Severity};

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub ok: bool,
    pub store: String,
    pub agents: Vec<String>,
    pub profiles: Vec<String>,
    pub issues: Vec<Issue>,
}

impl Report {
    pub fn exit_code(&self) -> i32 {
        if self.ok {
            0
        } else {
            1
        }
    }
}

pub fn run_checks(store: &StorePaths, force_user: bool) -> Result<Report, SkmError> {
    let cwd = env::current_dir()?;
    let store_display = display_path(store.root());

    let mut issues = Vec::new();
    let selected = match select_setup_lenient(&cwd, force_user) {
        Ok(selected) => Some(selected),
        Err(SkmError::SetupNotFound(_)) => None,
        Err(err) => {
            issues.push(checks::Issue::error_msg(
                "config.invalid",
                err.leaf().to_string(),
            ));
            None
        }
    };

    step("checking skill store");
    issues.extend(checks::check_store(store));

    if store.is_initialized() {
        let skill_ids: std::collections::HashSet<String> = crate::store::discover_skill_ids(store)?
            .into_iter()
            .collect();
        let disabled = crate::store::skills::read_disabled_ids(store)?;
        issues.extend(checks::check_index_with(store, &skill_ids, &disabled)?);
        issues.extend(checks::check_skills_on_disk(store)?);
        issues.extend(checks::check_meta_with(store, &skill_ids)?);
        issues.extend(checks::check_profiles_with(store, &skill_ids, &disabled)?);
        issues.extend(checks::check_remotes(store)?);
    }

    let (agents, profiles) = if let Some(ref selected) = selected {
        step("checking profiles");
        issues.extend(checks::check_config(store, selected));

        let agents = selected.setup.placement.resolved_agents();
        let profiles = selected.setup.profile.active.clone();

        // Every agent has to resolve before the link check runs: it walks all of their
        // directories at once, and an unknown agent is already reported by `check_config`.
        let agents_known = !agents.is_empty()
            && agents
                .iter()
                .all(|agent| crate::adapters::get_adapter(agent).is_ok());

        if !profiles.is_empty() && agents_known {
            step("checking links");
            issues.extend(checks::check_links(store, selected, &profiles)?);
        }

        (agents, profiles)
    } else {
        (Vec::new(), Vec::new())
    };

    let ok = !issues.iter().any(|issue| {
        matches!(
            issue.severity,
            checks::Severity::Warn | checks::Severity::Error
        )
    });

    Ok(Report {
        ok,
        store: store_display,
        agents,
        profiles,
        issues,
    })
}
