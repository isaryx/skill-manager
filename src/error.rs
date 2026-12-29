use std::path::PathBuf;

use serde::Serialize;
use thiserror::Error;

#[derive(Error, Debug)]
pub enum SkmError {
    #[error("store not initialized; run `skm init`")]
    StoreNotInitialized,

    #[error(
        "config file already exists: {0}; change agents with `skm use-agents` or `skm add-agent`; activate a \
         profile with `skm add-profile <name>` or `skm use-profiles`"
    )]
    SetupExists(PathBuf),

    #[error("config file not found: {0}")]
    SetupNotFound(PathBuf),

    #[error("application config not found: {0}")]
    AppConfigNotFound(PathBuf),

    #[error("home directory not found")]
    HomeNotFound,

    #[error("invalid application config {path}: {message}")]
    InvalidAppConfig { path: PathBuf, message: String },

    #[error("invalid skill id: {0}")]
    InvalidSkillId(String),

    #[error("invalid profile name: {0}")]
    InvalidProfileName(String),

    #[error("reserved name: {0}")]
    ReservedName(String),

    #[error("destination already exists: {0}")]
    DestinationExists(PathBuf),

    #[error("skill directory must contain SKILL.md at its root, or one or more SKILL.md files in subdirectories: {0}")]
    NotASkillDir(PathBuf),

    #[error("no skill directories found under {0}")]
    EmptySkillBundle(PathBuf),

    #[error("skill tree must not contain symlinks: {0}")]
    SymlinkInSkillTree(PathBuf),

    #[error("unknown agent: {0}")]
    UnknownAgent(String),

    #[error("config lists no target agents; run `skm use-agents` or `skm add-agent <agent>`")]
    NoTargetAgents,

    #[error("agent `{0}` is not a target in this setup")]
    AgentNotTarget(String),

    #[error("cannot remove the last target agent; add another agent first")]
    LastTargetAgentRemoval,

    #[error("profile not found: {0}; run `skm profile ls` to list available profiles")]
    ProfileNotFound(String),

    #[error("no profiles available; create one with `skm profile setup <name>`")]
    NoProfiles,

    #[error("profile is empty; add skills with `skm profile setup`")]
    EmptyProfile,

    #[error("no active profiles; run `skm use-profiles` or `skm add-profile <profile>`")]
    NoActiveProfile,

    #[error("profile `{0}` is not active")]
    ProfileNotActive(String),

    #[error("cannot remove active profile `{0}`; run `skm remove-profile {0}` first")]
    ActiveProfileRemoval(String),

    #[error("duplicate skill id in profile: {0}")]
    DuplicateSkillId(String),

    #[error("profile `{0}` cannot extend itself")]
    SelfExtend(String),

    #[error("duplicate extended profile: {0}")]
    DuplicateExtend(String),

    #[error("extend cycle between profiles: {0}")]
    ExtendCycle(String),

    #[error("extend chain is deeper than {limit}: {chain}")]
    ExtendTooDeep { limit: usize, chain: String },

    #[error("profile `{profile}` extends missing profile `{missing}`")]
    ExtendNotFound { profile: String, missing: String },

    #[error("cannot remove profile `{profile}`; extended by {extenders}")]
    ExtendedProfileRemoval { profile: String, extenders: String },

    #[error(
        "no profiles available to extend; a profile cannot extend itself, nor anything that \
         already extends it"
    )]
    NoExtendCandidates,

    #[error("skill library is empty; import skills with `skm pack import`")]
    EmptyPool,

    #[error("interactive mode requires a TTY; pass --agent <agent> and/or --store <path>")]
    NotATty,

    #[error("invalid skill store at {path}: {message}")]
    InvalidStore { path: PathBuf, message: String },

    #[error("profile selection cancelled")]
    SelectionCancelled,

    #[error("invalid profile file {path}: {message}")]
    InvalidProfile { path: PathBuf, message: String },

    #[error("invalid config file {path}: {message}")]
    InvalidSetup { path: PathBuf, message: String },

    #[error("resolve conflict for `{0}`: multiple candidates")]
    ResolveConflict(String),

    #[error("skill referenced by profile not found in store: {0}")]
    ResolveNotFound(String),

    #[error("skill not found: {0}")]
    SkillNotFound(String),

    #[error("refusing to remove without --force")]
    RefuseNonInteractiveRm,

    #[error("refusing to destroy without --force")]
    RefuseNonInteractiveDestroy,

    #[error("skill spec validation failed: {0}")]
    SkillSpecInvalid(String),

    #[error("git is not installed or not on PATH")]
    GitNotFound,

    #[error("git command failed: {command}: {stderr}")]
    GitCommandFailed { command: String, stderr: String },

    #[error("repo \"{0}\" already registered")]
    RepoAlreadyRegistered(String),

    #[error("URL already registered as \"{existing_name}\"")]
    RepoUrlAlreadyRegistered { url: String, existing_name: String },

    #[error("remote repo not found: {0}")]
    RepoNotFound(String),

    #[error("pack not found: {0}")]
    PackNotFound(String),

    #[error("pack `{name}` is referenced by profiles: {profiles}; pass --force to remove anyway")]
    PackReferencedByProfiles { name: String, profiles: String },

    #[error("library link for `{id}` is occupied: {path}")]
    LibraryLinkOccupied { id: String, path: PathBuf },

    #[error("failed to fetch skills.sh leaderboard: {message}")]
    SkillsShFetchFailed { message: String },

    #[error("{0}")]
    Usage(String),

    #[error("{operation}")]
    WithContext {
        operation: String,
        #[source]
        source: Box<SkmError>,
    },

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),

    #[error(transparent)]
    TomlSerialize(#[from] toml::ser::Error),

    #[error(transparent)]
    TomlDeserialize(#[from] toml::de::Error),
}

#[derive(Debug, Serialize)]
pub struct ErrorEnvelope {
    pub ok: bool,
    pub error: ErrorJson,
}

#[derive(Debug, Serialize)]
pub struct ErrorJson {
    pub code: &'static str,
    pub message: String,
    pub retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub operation: Option<String>,
}

impl SkmError {
    pub fn exit_code(&self) -> i32 {
        match self.leaf() {
            SkmError::Usage(_)
            | SkmError::DuplicateSkillId(_)
            | SkmError::ResolveConflict(_)
            | SkmError::InvalidProfileName(_)
            | SkmError::InvalidSkillId(_)
            | SkmError::InvalidSetup { .. }
            | SkmError::InvalidAppConfig { .. }
            | SkmError::InvalidProfile { .. }
            | SkmError::RepoAlreadyRegistered(_)
            | SkmError::RepoUrlAlreadyRegistered { .. }
            | SkmError::PackReferencedByProfiles { .. }
            | SkmError::ActiveProfileRemoval(_)
            | SkmError::ExtendedProfileRemoval { .. }
            | SkmError::SelfExtend(_)
            | SkmError::DuplicateExtend(_)
            | SkmError::ExtendCycle(_)
            | SkmError::ExtendTooDeep { .. }
            | SkmError::RefuseNonInteractiveRm
            | SkmError::RefuseNonInteractiveDestroy => 2,
            _ => 1,
        }
    }

    /// Stable machine-readable identifier. Agents should branch on this, not on [`Display`].
    pub fn code(&self) -> &'static str {
        match self.leaf() {
            SkmError::StoreNotInitialized => "store.not_initialized",
            SkmError::SetupExists(_) => "config.setup_exists",
            SkmError::SetupNotFound(_) => "config.not_found",
            SkmError::AppConfigNotFound(_) => "app_config.not_found",
            SkmError::HomeNotFound => "env.home_not_found",
            SkmError::InvalidAppConfig { .. } => "app_config.invalid",
            SkmError::InvalidSkillId(_) => "skill.invalid_id",
            SkmError::InvalidProfileName(_) => "profile.invalid_name",
            SkmError::ReservedName(_) => "store.reserved_name",
            SkmError::DestinationExists(_) => "skill.destination_exists",
            SkmError::NotASkillDir(_) => "skill.not_a_dir",
            SkmError::EmptySkillBundle(_) => "skill.empty_bundle",
            SkmError::SymlinkInSkillTree(_) => "skill.symlink_in_tree",
            SkmError::UnknownAgent(_) => "agent.unknown",
            SkmError::NoTargetAgents => "config.no_agents",
            SkmError::AgentNotTarget(_) => "agent.not_target",
            SkmError::LastTargetAgentRemoval => "agent.last_removal",
            SkmError::ProfileNotFound(_) => "profile.not_found",
            SkmError::NoProfiles => "profile.none_available",
            SkmError::EmptyProfile => "profile.empty",
            SkmError::NoActiveProfile => "profile.not_active",
            SkmError::ProfileNotActive(_) => "profile.not_in_active_set",
            SkmError::ActiveProfileRemoval(_) => "profile.active_removal",
            SkmError::DuplicateSkillId(_) => "profile.duplicate_skill",
            SkmError::SelfExtend(_) => "profile.self_extend",
            SkmError::DuplicateExtend(_) => "profile.duplicate_extend",
            SkmError::ExtendCycle(_) => "profile.extend_cycle",
            SkmError::ExtendTooDeep { .. } => "profile.extend_too_deep",
            SkmError::ExtendNotFound { .. } => "profile.extend_not_found",
            SkmError::ExtendedProfileRemoval { .. } => "profile.extended_removal",
            SkmError::NoExtendCandidates => "profile.no_extend_candidates",
            SkmError::EmptyPool => "store.empty_pool",
            SkmError::NotATty => "env.not_a_tty",
            SkmError::InvalidStore { .. } => "store.invalid",
            SkmError::SelectionCancelled => "interactive.selection_cancelled",
            SkmError::InvalidProfile { .. } => "profile.invalid_file",
            SkmError::InvalidSetup { .. } => "config.invalid",
            SkmError::ResolveConflict(_) => "resolve.conflict",
            SkmError::ResolveNotFound(_) => "resolve.not_found",
            SkmError::SkillNotFound(_) => "skill.not_found",
            SkmError::RefuseNonInteractiveRm => "interactive.refuse_rm",
            SkmError::RefuseNonInteractiveDestroy => "interactive.refuse_destroy",
            SkmError::SkillSpecInvalid(_) => "skill.spec_invalid",
            SkmError::GitNotFound => "git.not_found",
            SkmError::GitCommandFailed { .. } => "git.command_failed",
            SkmError::RepoAlreadyRegistered(_) => "remote.already_registered",
            SkmError::RepoUrlAlreadyRegistered { .. } => "remote.url_registered",
            SkmError::RepoNotFound(_) => "remote.not_found",
            SkmError::PackNotFound(_) => "pack.not_found",
            SkmError::PackReferencedByProfiles { .. } => "pack.referenced_by_profiles",
            SkmError::LibraryLinkOccupied { .. } => "remote.link_occupied",
            SkmError::SkillsShFetchFailed { .. } => "remote.skills_sh_fetch_failed",
            SkmError::Usage(_) => "usage.invalid",
            SkmError::WithContext { .. } => unreachable!("leaf() strips WithContext"),
            SkmError::Io(_) => "io.error",
            SkmError::Sqlite(_) => "store.index_error",
            SkmError::TomlSerialize(_) => "config.serialize_error",
            SkmError::TomlDeserialize(_) => "config.parse_error",
        }
    }

    pub fn retryable(&self) -> bool {
        matches!(self.leaf(), SkmError::SkillsShFetchFailed { .. })
    }

    pub fn op(self, operation: impl Into<String>) -> Self {
        SkmError::WithContext {
            operation: operation.into(),
            source: Box::new(self),
        }
    }

    pub fn leaf(&self) -> &SkmError {
        match self {
            SkmError::WithContext { source, .. } => source.leaf(),
            other => other,
        }
    }

    pub fn to_json(&self, verbose: bool) -> ErrorEnvelope {
        ErrorEnvelope {
            ok: false,
            error: ErrorJson {
                code: self.code(),
                message: self.leaf().to_string(),
                retryable: self.retryable(),
                operation: if verbose { self.top_operation() } else { None },
            },
        }
    }

    fn top_operation(&self) -> Option<String> {
        match self {
            SkmError::WithContext { operation, .. } => Some(operation.clone()),
            _ => None,
        }
    }
}

pub fn exit_code_from_error(err: &SkmError) -> i32 {
    err.exit_code()
}

/// Print a user-facing error: leaf domain message by default, full chain with `--verbose`.
///
/// With `--json`, writes one JSON envelope line to stderr instead of human text.
pub fn print_error(err: &SkmError, verbose: bool, json: bool) {
    if json {
        let envelope = err.to_json(verbose);
        eprintln!(
            "{}",
            serde_json::to_string(&envelope).unwrap_or_else(|_| {
                let escaped_msg = serde_json::to_string(&err.leaf().to_string())
                    .unwrap_or_else(|_| "\"internal error\"".to_string());
                format!(
                    r#"{{"ok":false,"error":{{"code":"{}","message":{escaped_msg},"retryable":false}}}}"#,
                    err.code()
                )
            })
        );
        return;
    }
    if verbose {
        print_error_verbose(err);
        return;
    }
    eprintln!(
        "error: {}",
        crate::progress::sanitize_text(&err.leaf().to_string())
    );
}

fn print_error_verbose(err: &SkmError) {
    match err {
        SkmError::WithContext { operation, source } => {
            eprintln!("error: {}", crate::progress::sanitize_text(operation));
            eprint!("  caused by: ");
            print_error_verbose_inner(source);
        }
        other => eprintln!(
            "error: {}",
            crate::progress::sanitize_text(&other.to_string())
        ),
    }
}

fn print_error_verbose_inner(err: &SkmError) {
    match err {
        SkmError::WithContext { operation, source } => {
            eprintln!("{}", crate::progress::sanitize_text(operation));
            eprint!("  caused by: ");
            print_error_verbose_inner(source);
        }
        other => eprintln!("{}", crate::progress::sanitize_text(&other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_and_resolve_conflict_are_exit_two() {
        assert_eq!(SkmError::Usage("x".into()).exit_code(), 2);
        assert_eq!(SkmError::ResolveConflict("tdd".into()).exit_code(), 2);
        assert_eq!(SkmError::DuplicateSkillId("docx".into()).exit_code(), 2);
        assert_eq!(SkmError::InvalidSkillId("Bad".into()).exit_code(), 2);
        assert_eq!(SkmError::RefuseNonInteractiveRm.exit_code(), 2);
        assert_eq!(SkmError::RefuseNonInteractiveDestroy.exit_code(), 2);
    }

    #[test]
    fn wrapped_errors_use_source_exit_code() {
        let err = SkmError::ResolveConflict("tdd".into()).op("syncing skills");
        assert_eq!(err.exit_code(), 2);
        assert!(matches!(err.leaf(), SkmError::ResolveConflict(_)));
    }

    #[test]
    fn domain_failures_are_exit_one() {
        assert_eq!(SkmError::EmptyProfile.exit_code(), 1);
        assert_eq!(SkmError::StoreNotInitialized.exit_code(), 1);
        assert_eq!(SkmError::HomeNotFound.exit_code(), 1);
    }

    #[test]
    fn wrapped_errors_use_leaf_code() {
        let err = SkmError::ResolveConflict("tdd".into()).op("syncing skills");
        assert_eq!(err.code(), "resolve.conflict");
    }

    #[test]
    fn skills_sh_fetch_is_retryable() {
        assert!(SkmError::SkillsShFetchFailed {
            message: "timeout".into()
        }
        .retryable());
        assert!(!SkmError::StoreNotInitialized.retryable());
    }

    #[test]
    fn json_envelope_uses_leaf_message_and_code() {
        let err = SkmError::ProfileNotFound("work".into()).op("loading profile");
        let envelope = err.to_json(false);
        assert_eq!(envelope.error.code, "profile.not_found");
        assert!(envelope.error.message.contains("work"));
        assert!(!envelope.error.retryable);
        assert!(envelope.error.operation.is_none());

        let verbose = err.to_json(true);
        assert_eq!(verbose.error.operation.as_deref(), Some("loading profile"));
        assert_eq!(verbose.error.code, "profile.not_found");
    }
}
