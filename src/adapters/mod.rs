use std::fs;
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};

use dialoguer::{Confirm, Input};

use crate::config::home_dir;
use crate::error::SkmError;
use crate::tui::{MultiSelect, MultiSelectItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupLevel {
    User,
    Project,
}

pub trait AgentAdapter {
    fn name(&self) -> &'static str;
    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError>;
}

fn user_skills_dir(agent_home: &str) -> Result<PathBuf, SkmError> {
    Ok(home_dir()?.join(agent_home).join("skills"))
}

pub struct ClaudeCodeAdapter;

impl AgentAdapter for ClaudeCodeAdapter {
    fn name(&self) -> &'static str {
        "claude-code"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => user_skills_dir(".claude")?,
            SetupLevel::Project => project_root.join(".claude").join("skills"),
        })
    }
}

pub struct CursorAdapter;

impl AgentAdapter for CursorAdapter {
    fn name(&self) -> &'static str {
        "cursor"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => user_skills_dir(".cursor")?,
            SetupLevel::Project => project_root.join(".cursor").join("skills"),
        })
    }
}

/// Agents that document `.agents/skills` as a native or interoperable skills path.
pub const GENERIC_AGENT_CLIENTS: &str = "Codex, Cursor, Gemini CLI, Copilot CLI, Antigravity";

/// [Agent Skills](https://agentskills.io) layout (`.agents/skills`). Used natively by Codex;
/// Cursor, Gemini CLI, and Copilot CLI also read this path as an interoperable alias.
pub struct GenericAdapter;

impl AgentAdapter for GenericAdapter {
    fn name(&self) -> &'static str {
        "generic"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => user_skills_dir(".agents")?,
            SetupLevel::Project => project_root.join(".agents").join("skills"),
        })
    }
}

pub struct GeminiCliAdapter;

impl AgentAdapter for GeminiCliAdapter {
    fn name(&self) -> &'static str {
        "gemini-cli"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => user_skills_dir(".gemini")?,
            SetupLevel::Project => project_root.join(".gemini").join("skills"),
        })
    }
}

pub struct CopilotCliAdapter;

impl AgentAdapter for CopilotCliAdapter {
    fn name(&self) -> &'static str {
        "copilot-cli"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => user_skills_dir(".copilot")?,
            SetupLevel::Project => project_root.join(".github").join("skills"),
        })
    }
}

pub struct AntigravityAdapter;

impl AgentAdapter for AntigravityAdapter {
    fn name(&self) -> &'static str {
        "antigravity"
    }

    fn target_dir(&self, level: SetupLevel, project_root: &Path) -> Result<PathBuf, SkmError> {
        Ok(match level {
            SetupLevel::User => home_dir()?.join(".gemini").join("config").join("skills"),
            SetupLevel::Project => project_root.join(".agents").join("skills"),
        })
    }
}

pub fn get_adapter(name: &str) -> Result<Box<dyn AgentAdapter>, SkmError> {
    match name {
        "claude-code" => Ok(Box::new(ClaudeCodeAdapter)),
        "cursor" => Ok(Box::new(CursorAdapter)),
        "generic" => Ok(Box::new(GenericAdapter)),
        "gemini-cli" => Ok(Box::new(GeminiCliAdapter)),
        "copilot-cli" => Ok(Box::new(CopilotCliAdapter)),
        "antigravity" => Ok(Box::new(AntigravityAdapter)),
        other => Err(SkmError::UnknownAgent(other.to_string())),
    }
}

/// One agent and the skills directory it places into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTarget {
    pub agent: String,
    pub dir: PathBuf,
}

pub fn resolve_target_dir(
    agent: &str,
    level: SetupLevel,
    project_root: &Path,
) -> Result<AgentTarget, SkmError> {
    let adapter = get_adapter(agent)?;
    Ok(AgentTarget {
        agent: agent.to_string(),
        dir: adapter.target_dir(level, project_root)?,
    })
}

/// Resolve every agent to its skills directory, keeping the caller's order and dropping
/// agents that repeat a directory already covered.
pub fn resolve_target_dirs(
    agents: &[String],
    level: SetupLevel,
    project_root: &Path,
) -> Result<Vec<AgentTarget>, SkmError> {
    let mut targets: Vec<AgentTarget> = Vec::with_capacity(agents.len());
    for agent in agents {
        let target = resolve_target_dir(agent, level, project_root)?;
        if !targets.iter().any(|seen| seen.dir == target.dir) {
            targets.push(target);
        }
    }
    Ok(targets)
}

/// Prompt once when any target agent's skills directory already holds entries.
///
/// The check is per directory rather than per agent so that two agents sharing a directory are
/// only mentioned once.
pub fn confirm_agent_skills_dirs_if_nonempty(
    agents: &[String],
    level: SetupLevel,
    project_root: &Path,
    accept_existing: bool,
) -> Result<(), SkmError> {
    let mut occupied = Vec::new();
    for target in resolve_target_dirs(agents, level, project_root)? {
        if !target.dir.is_dir() {
            continue;
        }
        if fs::read_dir(&target.dir)?.next().is_some() {
            occupied.push(target);
        }
    }

    if occupied.is_empty() {
        return Ok(());
    }

    if accept_existing {
        crate::progress::step(
            "agent skills directories have existing entries; skm will only manage its own \
             symlinks",
        );
        return Ok(());
    }

    let listed = occupied
        .iter()
        .map(|target| format!("{} ({})", target.agent, target.dir.display()))
        .collect::<Vec<_>>()
        .join(", ");

    if !io::stdin().is_terminal() {
        return Err(SkmError::Usage(format!(
            "agent skills directory is not empty: {listed}; pass --accept-existing-skills to \
             proceed (skm will not remove project or hand-installed skills)"
        )));
    }

    let proceed = Confirm::new()
        .with_prompt(format!(
            "These agent skills directories already contain skills: {listed}.\n\
             skm only manages its own symlinks and will not remove project or hand-installed \
             skills. Names already taken will be skipped during sync.\n\
             Continue?"
        ))
        .default(false)
        .interact()
        .map_err(|_| SkmError::SelectionCancelled)?;

    if proceed {
        Ok(())
    } else {
        Err(SkmError::SelectionCancelled)
    }
}

pub fn interactive_select_store_location(default: &Path) -> Result<PathBuf, SkmError> {
    if !io::stdin().is_terminal() {
        return Err(SkmError::NotATty);
    }

    let input: String = Input::new()
        .with_prompt("Skill store location")
        .default(default.display().to_string())
        .interact_text()
        .map_err(|_| SkmError::SelectionCancelled)?;

    let path = input.trim();
    if path.is_empty() {
        return Err(SkmError::Usage(
            "store location cannot be empty".to_string(),
        ));
    }

    Ok(crate::config::expand_tilde(Path::new(path)))
}

const INIT_AGENTS: &[&str] = &[
    "generic",
    "claude-code",
    "cursor",
    "gemini-cli",
    "copilot-cli",
    "antigravity",
];

/// Canonical ids shown in the agent picker and cleaned by `skm destroy`.
pub fn known_agent_ids() -> &'static [&'static str] {
    INIT_AGENTS
}

fn agent_skills_dir_exists(agent: &str, level: SetupLevel, scan_root: &Path) -> bool {
    if skills_dir_for_detection(agent, level, scan_root).is_some_and(|dir| dir.is_dir()) {
        return true;
    }

    // Codex may create ~/.codex before ~/.agents/skills exists.
    agent == "generic" && level == SetupLevel::User && scan_root.join(".codex").is_dir()
}

/// Skills directory to probe for install detection.
///
/// User-level adapters resolve against process `$HOME`; re-root onto `scan_root` so tests can
/// pass a temp directory without mutating the environment. In production `scan_root` is `$HOME`,
/// so this is a no-op.
fn skills_dir_for_detection(agent: &str, level: SetupLevel, scan_root: &Path) -> Option<PathBuf> {
    let path = get_adapter(agent)
        .ok()
        .and_then(|adapter| adapter.target_dir(level, scan_root).ok())?;

    match level {
        SetupLevel::Project => Some(path),
        SetupLevel::User => {
            let home = home_dir().ok()?;
            path.strip_prefix(&home).ok().map(|rel| scan_root.join(rel))
        }
    }
}

fn detect_installed_agents(
    level: SetupLevel,
    project_root: &Path,
) -> Result<Vec<String>, SkmError> {
    let scan_root = match level {
        SetupLevel::Project => project_root.to_path_buf(),
        SetupLevel::User => home_dir()?,
    };
    Ok(installed_agents_at(&scan_root, level))
}

fn installed_agents_at(scan_root: &Path, level: SetupLevel) -> Vec<String> {
    INIT_AGENTS
        .iter()
        .filter(|&agent| agent_skills_dir_exists(agent, level, scan_root))
        .map(|agent| (*agent).to_string())
        .collect()
}

fn effective_preselected(
    preselected: &[String],
    level: SetupLevel,
    project_root: &Path,
) -> Result<Vec<String>, SkmError> {
    if preselected.is_empty() {
        detect_installed_agents(level, project_root)
    } else {
        Ok(preselected.to_vec())
    }
}

pub fn interactive_select_agents(
    preselected: &[String],
    level: SetupLevel,
    project_root: &Path,
) -> Result<Vec<String>, SkmError> {
    if !io::stdin().is_terminal() {
        return Err(SkmError::NotATty);
    }

    let preselected = effective_preselected(preselected, level, project_root)?;

    let mut items = Vec::with_capacity(INIT_AGENTS.len());
    for &agent in INIT_AGENTS {
        items.push(
            MultiSelectItem::new(agent)
                .hint(agent_hint(agent, level, project_root)?)
                .selected(preselected.iter().any(|id| id == agent)),
        );
    }

    let chosen = MultiSelect::new("Target agents").items(items).interact()?;

    if chosen.is_empty() {
        return Err(SkmError::Usage(
            "no agent selected; pick at least one with space".to_string(),
        ));
    }

    Ok(chosen)
}

pub(crate) fn format_agent_skills_path(
    agent: &str,
    level: SetupLevel,
    project_root: &Path,
) -> Result<String, SkmError> {
    let adapter = get_adapter(agent)?;
    let path = adapter.target_dir(level, project_root)?;
    if level == SetupLevel::User {
        let home = home_dir()?;
        if let Ok(rel) = path.strip_prefix(&home) {
            return Ok(format!("~/{}", rel.to_string_lossy()));
        }
    }
    Ok(path
        .strip_prefix(project_root)
        .unwrap_or(&path)
        .to_string_lossy()
        .trim_start_matches("./")
        .to_string())
}

/// Secondary text for an agent's row: where it places skills, and for the interoperable
/// `.agents/skills` layout, which clients read it.
fn agent_hint(agent: &str, level: SetupLevel, project_root: &Path) -> Result<String, SkmError> {
    let path = format_agent_skills_path(agent, level, project_root)?;
    Ok(match agent {
        "generic" => format!("{path} — {GENERIC_AGENT_CLIENTS}"),
        _ => path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_hint_shows_project_skills_path() {
        let hint = agent_hint("generic", SetupLevel::Project, Path::new("/tmp/proj")).unwrap();
        assert!(hint.contains(".agents/skills"));
    }

    #[test]
    fn agent_hint_shows_user_skills_path() {
        let home = home_dir().unwrap();
        let hint = agent_hint("claude-code", SetupLevel::User, &home).unwrap();
        assert!(hint.contains("~/.claude/skills"));
    }

    #[test]
    fn resolve_target_dirs_drops_duplicate_agents() {
        let agents = vec![
            "generic".to_string(),
            "generic".to_string(),
            "cursor".to_string(),
        ];
        let targets =
            resolve_target_dirs(&agents, SetupLevel::Project, Path::new("/tmp/proj")).unwrap();
        assert_eq!(
            targets
                .iter()
                .map(|target| target.agent.as_str())
                .collect::<Vec<_>>(),
            vec!["generic", "cursor"]
        );
    }
    #[test]
    fn known_agent_ids_all_resolve() {
        for agent in known_agent_ids() {
            get_adapter(agent).unwrap_or_else(|_| panic!("{agent}"));
        }
        let all_agents: Vec<String> = known_agent_ids()
            .iter()
            .map(|agent| (*agent).to_string())
            .collect();
        let user_targets =
            resolve_target_dirs(&all_agents, SetupLevel::User, Path::new("/tmp/proj")).unwrap();
        assert_eq!(user_targets.len(), known_agent_ids().len());

        // `generic` and `antigravity` share `.agents/skills` at project level.
        let project_targets =
            resolve_target_dirs(&all_agents, SetupLevel::Project, Path::new("/tmp/proj")).unwrap();
        assert_eq!(project_targets.len(), known_agent_ids().len() - 1);
    }

    #[test]
    fn resolve_target_dirs_rejects_unknown_agent() {
        let agents = vec!["windsurf".to_string()];
        assert!(matches!(
            resolve_target_dirs(&agents, SetupLevel::Project, Path::new("/tmp/proj")),
            Err(SkmError::UnknownAgent(_))
        ));
    }

    #[test]
    fn cursor_uses_cursor_skills_path() {
        let adapter = CursorAdapter;
        let project = Path::new("/tmp/proj");
        assert_eq!(
            adapter.target_dir(SetupLevel::Project, project).unwrap(),
            project.join(".cursor/skills")
        );
        let home = home_dir().unwrap();
        assert_eq!(
            adapter.target_dir(SetupLevel::User, project).unwrap(),
            home.join(".cursor/skills")
        );
    }

    #[test]
    fn unknown_agent_id_is_rejected() {
        assert!(matches!(
            get_adapter("codex"),
            Err(SkmError::UnknownAgent(agent)) if agent == "codex"
        ));
    }

    #[test]
    fn agent_hint_notes_generic_clients() {
        let hint = agent_hint("generic", SetupLevel::Project, Path::new("/tmp/proj")).unwrap();
        assert!(hint.contains("Codex"));
        assert!(hint.contains("Cursor"));
        assert!(hint.contains("Gemini CLI"));
        assert!(hint.contains("Copilot CLI"));
        assert!(hint.contains("Antigravity"));
    }

    #[test]
    fn gemini_cli_uses_gemini_skills_path() {
        let adapter = GeminiCliAdapter;
        let project = Path::new("/tmp/proj");
        assert_eq!(
            adapter.target_dir(SetupLevel::Project, project).unwrap(),
            project.join(".gemini/skills")
        );
    }

    #[test]
    fn copilot_cli_uses_github_skills_path() {
        let adapter = CopilotCliAdapter;
        let project = Path::new("/tmp/proj");
        assert_eq!(
            adapter.target_dir(SetupLevel::Project, project).unwrap(),
            project.join(".github/skills")
        );
        let home = home_dir().unwrap();
        assert_eq!(
            adapter.target_dir(SetupLevel::User, project).unwrap(),
            home.join(".copilot/skills")
        );
    }

    #[test]
    fn antigravity_uses_agents_and_gemini_config_skills_paths() {
        let adapter = AntigravityAdapter;
        let project = Path::new("/tmp/proj");
        assert_eq!(
            adapter.target_dir(SetupLevel::Project, project).unwrap(),
            project.join(".agents/skills")
        );
        let home = home_dir().unwrap();
        assert_eq!(
            adapter.target_dir(SetupLevel::User, project).unwrap(),
            home.join(".gemini/config/skills")
        );
    }

    #[test]
    fn installed_agents_at_user_level_detects_antigravity_in_gemini_config() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".gemini/config/skills")).unwrap();

        let installed = installed_agents_at(home.path(), SetupLevel::User);
        assert_eq!(installed, vec!["antigravity".to_string()]);
    }

    #[test]
    fn installed_agents_at_user_level_detects_skills_dirs() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".claude/skills")).unwrap();
        fs::create_dir_all(home.path().join(".agents/skills")).unwrap();

        let installed = installed_agents_at(home.path(), SetupLevel::User);
        assert_eq!(
            installed,
            vec!["generic".to_string(), "claude-code".to_string()]
        );
    }

    #[test]
    fn installed_agents_at_user_level_detects_codex_before_agents_skills() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".codex")).unwrap();

        let installed = installed_agents_at(home.path(), SetupLevel::User);
        assert_eq!(installed, vec!["generic".to_string()]);
    }

    #[test]
    fn installed_agents_at_user_level_ignores_config_dir_without_skills() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".claude")).unwrap();

        assert!(installed_agents_at(home.path(), SetupLevel::User).is_empty());
    }

    #[test]
    fn installed_agents_at_user_level_ignores_missing_dirs() {
        let home = tempfile::tempdir().unwrap();
        assert!(installed_agents_at(home.path(), SetupLevel::User).is_empty());
    }

    #[test]
    fn installed_agents_at_project_level_scans_project_root() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join(".cursor/skills")).unwrap();
        fs::create_dir_all(project.path().join(".github/skills")).unwrap();

        let installed = installed_agents_at(project.path(), SetupLevel::Project);
        assert_eq!(
            installed,
            vec!["cursor".to_string(), "copilot-cli".to_string()]
        );
    }

    #[test]
    fn installed_agents_at_project_level_ignores_config_dir_without_skills() {
        let project = tempfile::tempdir().unwrap();
        fs::create_dir_all(project.path().join(".github/workflows")).unwrap();
        fs::create_dir_all(project.path().join(".cursor")).unwrap();

        assert!(installed_agents_at(project.path(), SetupLevel::Project).is_empty());
    }

    #[test]
    fn installed_agents_at_project_level_is_empty_without_skills_dirs() {
        let project = tempfile::tempdir().unwrap();

        assert!(installed_agents_at(project.path(), SetupLevel::Project).is_empty());
    }
}
