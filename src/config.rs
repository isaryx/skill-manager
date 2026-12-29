use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::adapters::get_adapter;
use crate::error::SkmError;

pub mod app;

pub use app::{
    app_config_dir, app_config_path, app_store_path, read_app_config, try_read_app_config,
    write_app_config, AppConfig,
};

pub const SETUP_VERSION: u32 = 1;
pub const SETUP_FILENAME: &str = ".skm.toml";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SetupFile {
    pub version: u32,
    pub placement: PlacementSection,
    #[serde(default)]
    pub profile: ProfileSection,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlacementSection {
    /// Every agent this setup places skills into, in the order the user picked them.
    pub agents: Vec<String>,
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub ignore_links: bool,
}

impl PlacementSection {
    /// The agents to place into, with duplicates dropped.
    pub fn resolved_agents(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::with_capacity(self.agents.len());
        for agent in &self.agents {
            if !out.contains(agent) {
                out.push(agent.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileSection {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub active: Vec<String>,
}

impl ProfileSection {
    pub fn is_active(&self, name: &str) -> bool {
        self.active.iter().any(|profile| profile == name)
    }
}

pub const PACK_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PackKind {
    Local,
    Remote,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PackRegistration {
    pub version: u32,
    pub name: String,
    pub kind: PackKind,
    pub updated_at: String,
    /// Remote: clone URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Local: directory the pack was imported from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// Remote: relative to `.skm/` (e.g. `remotes/owner/repo`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Remote: relative path within checkout; empty when the repo root is a single skill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skills_root: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloned_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_pull_error: Option<String>,
    /// Remote: branch, tag, or commit to track instead of the default branch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Local: copy or move.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_at: Option<String>,
}

impl PackKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Remote => "remote",
        }
    }
}

impl PackRegistration {
    pub fn is_remote(&self) -> bool {
        self.kind == PackKind::Remote
    }

    pub fn is_local(&self) -> bool {
        self.kind == PackKind::Local
    }

    pub fn remote_url(&self) -> Result<&str, SkmError> {
        self.url.as_deref().ok_or_else(|| SkmError::InvalidStore {
            path: PathBuf::from(format!(".skm/packs/{}.toml", self.name)),
            message: "remote pack missing url".into(),
        })
    }

    pub fn checkout_rel(&self) -> Result<&str, SkmError> {
        self.checkout
            .as_deref()
            .ok_or_else(|| SkmError::InvalidStore {
                path: PathBuf::from(format!(".skm/packs/{}.toml", self.name)),
                message: "remote pack missing checkout".into(),
            })
    }

    pub fn validate(&self, path: &Path) -> Result<(), SkmError> {
        use crate::util::validate_store_entry_name;

        if self.version != PACK_VERSION {
            return Err(Self::invalid(
                path,
                format!(
                    "unsupported pack version {} (expected {})",
                    self.version, PACK_VERSION
                ),
            ));
        }
        validate_store_entry_name(&self.name)?;
        match self.kind {
            PackKind::Local => {
                if self.url.is_some() {
                    return Err(Self::invalid(path, "local pack must not have url"));
                }
                if self.checkout.is_some() {
                    return Err(Self::invalid(path, "local pack must not have checkout"));
                }
            }
            PackKind::Remote => {
                if self.url.as_ref().is_none_or(|url| url.is_empty()) {
                    return Err(Self::invalid(path, "remote pack missing url"));
                }
                if let Some(checkout) = self.checkout.as_deref() {
                    if checkout.is_empty() {
                        return Err(Self::invalid(path, "remote pack missing checkout"));
                    }
                    crate::store::remote::paths::validate_checkout_rel(checkout, path)?;
                } else {
                    return Err(Self::invalid(path, "remote pack missing checkout"));
                }
            }
        }
        Ok(())
    }

    fn invalid(path: &Path, message: impl Into<String>) -> SkmError {
        SkmError::InvalidStore {
            path: path.to_path_buf(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMeta {
    pub source_type: String,
    pub path: String,
    pub hash: String,
    pub imported_at: String,
    pub transfer: String,
    /// Registered repo namespace for repo-qualified ids (`--repo` import today; git remote later).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repo_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// Last time this skill's remote commit was recorded (pull or sync).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub synced_at: Option<String>,
}

impl SkillMeta {
    pub fn new(
        source_type: impl Into<String>,
        path: impl Into<String>,
        hash: impl Into<String>,
        imported_at: impl Into<String>,
        transfer: impl Into<String>,
    ) -> Self {
        Self {
            source_type: source_type.into(),
            path: path.into(),
            hash: hash.into(),
            imported_at: imported_at.into(),
            transfer: transfer.into(),
            repo_name: None,
            remote_url: None,
            commit: None,
            synced_at: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileFile {
    /// Names of profiles whose skills this profile also includes, resolved at placement time.
    /// Declared before `skill` so TOML serialization emits it above the `[[skill]]` tables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extends: Vec<String>,
    #[serde(default)]
    pub skill: Vec<ProfileSkillEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProfileSkillEntry {
    pub id: String,
}

pub fn default_setup(agents: &[String]) -> SetupFile {
    SetupFile {
        version: SETUP_VERSION,
        placement: PlacementSection {
            agents: agents.to_vec(),
            ignore_links: true,
        },
        profile: ProfileSection::default(),
    }
}

fn default_true() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

pub fn write_setup(path: &Path, setup: &SetupFile) -> Result<(), SkmError> {
    // Not `to_string_pretty`: it breaks arrays across lines, turning the one-line agent list
    // into five, and this file is meant to be read and hand-edited.
    let content = toml::to_string(setup)?;
    crate::util::atomic_write(path, content)?;
    Ok(())
}

pub fn read_setup(path: &Path) -> Result<SetupFile, SkmError> {
    let setup = read_setup_raw(path)?;
    validate_setup_agents(&setup)?;
    Ok(setup)
}

pub fn read_setup_raw(path: &Path) -> Result<SetupFile, SkmError> {
    let content = fs::read_to_string(path).map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            SkmError::SetupNotFound(path.to_path_buf())
        } else {
            SkmError::Io(e)
        }
    })?;
    let setup: SetupFile = toml::from_str(&content).map_err(|e| SkmError::InvalidSetup {
        path: path.to_path_buf(),
        message: e.to_string(),
    })?;
    if setup.version != SETUP_VERSION {
        return Err(SkmError::InvalidSetup {
            path: path.to_path_buf(),
            message: format!(
                "unsupported setup version {} (expected {})",
                setup.version, SETUP_VERSION
            ),
        });
    }
    Ok(setup)
}

pub fn validate_setup_agents(setup: &SetupFile) -> Result<(), SkmError> {
    if setup.placement.agents.is_empty() {
        return Err(SkmError::NoTargetAgents);
    }
    for agent in &setup.placement.agents {
        get_adapter(agent)?;
    }
    Ok(())
}

pub fn user_setup_path() -> Result<PathBuf, SkmError> {
    Ok(home_dir()?.join(SETUP_FILENAME))
}

pub fn project_setup_path(cwd: &Path) -> PathBuf {
    cwd.join(SETUP_FILENAME)
}

pub fn home_dir() -> Result<PathBuf, SkmError> {
    directories::UserDirs::new()
        .map(|d| d.home_dir().to_path_buf())
        .ok_or(SkmError::HomeNotFound)
}

pub fn expand_tilde(path: &Path) -> PathBuf {
    if let Ok(home) = home_dir() {
        if path == Path::new("~") {
            return home;
        }
        if let Ok(rest) = path.strip_prefix("~") {
            return home.join(rest);
        }
    }
    path.to_path_buf()
}

pub fn default_store_root() -> Result<PathBuf, SkmError> {
    Ok(home_dir()?.join(".skill-store"))
}

pub fn resolve_store_root(cli_store: Option<&Path>) -> Result<PathBuf, SkmError> {
    if let Some(s) = cli_store {
        return Ok(expand_tilde(s));
    }
    if let Ok(env) = std::env::var("SKM_STORE") {
        if !env.is_empty() {
            return Ok(expand_tilde(Path::new(&env)));
        }
    }
    if let Some(config) = try_read_app_config()? {
        return Ok(expand_tilde(&app_store_path(&config)));
    }
    default_store_root()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{lock_env, EnvGuard};
    use tempfile::TempDir;

    #[test]
    fn cli_store_beats_env() {
        let _lock = lock_env();
        let _env = EnvGuard::set("SKM_STORE", "/from-env");
        let cli = PathBuf::from("/from-cli");
        assert_eq!(resolve_store_root(Some(&cli)).unwrap(), cli);
    }

    #[test]
    fn env_beats_app_config() {
        let _lock = lock_env();
        let tmp = TempDir::new().unwrap();
        let _xdg = EnvGuard::set(
            "XDG_CONFIG_HOME",
            tmp.path().join("config").to_str().unwrap(),
        );
        write_app_config(&tmp.path().join("from-config")).unwrap();
        let _env = EnvGuard::set("SKM_STORE", "/from-env");
        assert_eq!(
            resolve_store_root(None).unwrap(),
            PathBuf::from("/from-env")
        );
    }

    #[test]
    fn app_config_used_when_env_unset() {
        let _lock = lock_env();
        let tmp = TempDir::new().unwrap();
        let store = tmp.path().join("from-config");
        let _xdg = EnvGuard::set(
            "XDG_CONFIG_HOME",
            tmp.path().join("config").to_str().unwrap(),
        );
        let _env = EnvGuard::remove("SKM_STORE");
        write_app_config(&store).unwrap();
        assert_eq!(resolve_store_root(None).unwrap(), store);
    }

    #[test]
    fn empty_skm_store_falls_through() {
        let _lock = lock_env();
        let tmp = TempDir::new().unwrap();
        let store = tmp.path().join("from-config");
        let _xdg = EnvGuard::set(
            "XDG_CONFIG_HOME",
            tmp.path().join("config").to_str().unwrap(),
        );
        let _env = EnvGuard::set("SKM_STORE", "");
        write_app_config(&store).unwrap();
        assert_eq!(resolve_store_root(None).unwrap(), store);
    }

    #[test]
    fn agents_list_is_read_in_order() {
        let setup: SetupFile =
            toml::from_str("version = 1\n[placement]\nagents = [\"cursor\", \"claude-code\"]\n")
                .unwrap();
        assert_eq!(
            setup.placement.agents,
            vec!["cursor".to_string(), "claude-code".to_string()]
        );
    }

    #[test]
    fn resolved_agents_drops_repeats() {
        let setup: SetupFile = toml::from_str(
            "version = 1\n[placement]\nagents = [\"cursor\", \"cursor\", \"claude-code\"]\n",
        )
        .unwrap();
        assert_eq!(
            setup.placement.resolved_agents(),
            vec!["cursor".to_string(), "claude-code".to_string()]
        );
    }

    #[test]
    fn an_empty_agent_list_is_rejected() {
        let setup: SetupFile = toml::from_str("version = 1\n[placement]\nagents = []\n").unwrap();
        assert!(matches!(
            validate_setup_agents(&setup),
            Err(SkmError::NoTargetAgents)
        ));
    }

    #[test]
    fn an_unknown_agent_is_rejected() {
        let setup: SetupFile =
            toml::from_str("version = 1\n[placement]\nagents = [\"cursor\", \"windsurf\"]\n")
                .unwrap();
        assert!(matches!(
            validate_setup_agents(&setup),
            Err(SkmError::UnknownAgent(agent)) if agent == "windsurf"
        ));
    }

    #[test]
    fn active_profiles_list_is_read_in_order() {
        let setup: SetupFile = toml::from_str(
            "version = 1\n[placement]\nagents = [\"claude-code\"]\n[profile]\nactive = [\"work\", \"personal\"]\n",
        )
        .unwrap();
        assert_eq!(
            setup.profile.active,
            vec!["work".to_string(), "personal".to_string()]
        );
    }

    #[test]
    fn ignore_links_defaults_on_and_can_be_disabled() {
        let defaulted: SetupFile =
            toml::from_str("version = 1\n[placement]\nagents = [\"claude-code\"]\n").unwrap();
        assert!(defaulted.placement.ignore_links);

        let disabled: SetupFile = toml::from_str(
            "version = 1\n[placement]\nagents = [\"claude-code\"]\nignore_links = false\n",
        )
        .unwrap();
        assert!(!disabled.placement.ignore_links);
        assert!(!toml::to_string(&defaulted)
            .unwrap()
            .contains("ignore_links"));
        assert!(toml::to_string(&disabled)
            .unwrap()
            .contains("ignore_links = false"));
    }

    #[test]
    fn pack_registration_rejects_checkout_traversal() {
        let reg = PackRegistration {
            version: PACK_VERSION,
            name: "evil".into(),
            kind: PackKind::Remote,
            updated_at: "2026-01-01T00:00:00Z".into(),
            url: Some("https://github.com/o/r.git".into()),
            source_path: None,
            checkout: Some("../../../tmp/evil".into()),
            commit: None,
            skills_root: None,
            cloned_at: None,
            last_pull_error: None,
            pin: None,
            transfer: None,
            imported_at: None,
        };
        assert!(reg.validate(Path::new("evil.toml")).is_err());

        let mut abs = reg.clone();
        abs.checkout = Some("/tmp/evil".into());
        assert!(abs.validate(Path::new("evil.toml")).is_err());

        let mut ok = reg;
        ok.checkout = Some("remotes/o/r".into());
        assert!(ok.validate(Path::new("evil.toml")).is_ok());
    }

    #[test]
    fn expand_tilde_expands_home_prefix() {
        let home = home_dir().unwrap();
        assert_eq!(expand_tilde(Path::new("~")), home);
        assert_eq!(expand_tilde(Path::new("~/.skm")), home.join(".skm"));
        assert_eq!(
            expand_tilde(Path::new("/abs/path")),
            PathBuf::from("/abs/path")
        );
    }
}
