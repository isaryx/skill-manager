use clap::{CommandFactory, Parser, Subcommand};
use std::path::PathBuf;

use crate::color::ColorWhen;

pub mod agent;
pub mod destroy;
pub mod doctor;
pub mod freeze;
pub mod help;
pub mod import;
pub mod init;
pub mod ls;
pub mod output;
pub mod pack;
pub mod profile;
pub mod scan;
pub mod search;
pub mod skill;
pub mod status;
pub mod sync;
pub mod use_agents;
pub mod use_cmd;

pub use agent::{unique_agent_ids, Agent};

/// Root [`clap::Command`] with grouped help sections.
pub fn cli_command() -> clap::Command {
    help::apply_grouped_help(Cli::command())
}

#[derive(Parser, Debug)]
#[command(
    name = "skm",
    version,
    about = "Manage AI agent skills from one local store",
    long_about = "Keep canonical skill directories in a store, select them with profiles, and \
                  symlink the active profiles into the agent skills directory (Claude Code, \
                  Cursor, or the generic Agent Skills layout).",
    after_help = "Examples:\n  \
                  skm init --agent claude-code,cursor\n  \
                  skm pack import ./my-skill && skm profile setup work && skm add-profile work\n\n\
                  Pass --help for the full workflow, automation flags, and exit codes.",
    after_long_help = "Examples:\n  \
                       skm init --agent claude-code\n  \
                       skm pack import ./my-skill\n  \
                       skm profile setup work && skm add-profile work\n\n\
                       Project commands require `./.skm.toml` unless --user.\n\n\
                       Automation:\n  \
                       Select the store with SKM_STORE or --store.\n  \
                       --json works with `status`, `ls`, `search`, `skill ls`, `skill validate`, \
                       `doctor`, and `pack ls`; data goes to stdout, progress and errors to stderr.\n  \
                       --dry-run works with `sync`, `pack pull`, `pack rm`, `add-profile`, `remove-profile`, `skill rm`, \
                       and `destroy`.\n  \
                       Exit codes: 0 success, 1 runtime or health failure, 2 usage or resolve \
                       conflict.\n  \
                       With `--json`, failures emit a structured error envelope on stderr; branch \
                       on `error.code`, not `error.message`.\n\n\
                       Docs and issues: https://github.com/isaryx/skill-manager"
)]
pub struct Cli {
    /// Enable verbose logging on stderr
    #[arg(short, long, global = true)]
    pub verbose: bool,

    /// Store root directory (env: SKM_STORE)
    #[arg(long, global = true)]
    pub store: Option<PathBuf>,

    /// Emit machine-readable JSON on stdout (`status`, `ls`, `search`, `skill ls`, `skill validate`, `doctor`, `pack ls` only); failures emit a JSON error envelope on stderr
    #[arg(long, global = true)]
    pub json: bool,

    /// Preview changes without writing (`sync`, `pack pull`, `pack rm`, `add-profile`, `remove-profile`, `skill rm`, `destroy` only)
    #[arg(long, global = true)]
    pub dry_run: bool,

    /// When to colorize human output (`auto` respects NO_COLOR)
    #[arg(long, global = true, value_enum, default_value_t = ColorWhen::Auto)]
    pub color: ColorWhen,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Set up the skill store and project config (`.skm.toml`)
    #[command(
        long_about = "Initialize the skill store and write project configuration to \
                      `./.skm.toml`.\n\n\
                      Existing project or hand-installed skills are preserved. Name conflicts \
                      are reported by `skm status` and `skm doctor`.",
        after_help = "Automation:\n  For non-interactive use, pass --agent (repeat it, or \
                      comma-separate, for several agents). If a target agent directory already \
                      contains skills, also pass --accept-existing-skills.\n  An existing \
                      `./.skm.toml` is refused; use `skm use-agents` and `skm use-profiles`. \
                      Pass --force to overwrite the file."
    )]
    Init {
        /// Target agents for this project (repeatable, comma-separated)
        #[arg(long = "agent", value_name = "AGENT", value_delimiter = ',')]
        agent: Vec<Agent>,
        /// Overwrite an existing `.skm.toml`
        #[arg(long)]
        force: bool,
        /// Proceed when the agent skills directory already has entries (non-interactive)
        #[arg(long = "accept-existing-skills")]
        accept_existing_skills: bool,
        /// Write user-level config at `~/.skm.toml` instead of `./.skm.toml`
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Create and manage profiles
    Profile {
        #[command(subcommand)]
        action: ProfileAction,
    },
    /// Manage skills in the store
    Skill {
        #[command(subcommand)]
        action: SkillAction,
    },
    /// Choose active profiles and sync skill links (interactive)
    #[command(
        name = "use-profiles",
        long_about = "Choose which profiles are active and sync their combined skill links.\n\n\
                      Opens a searchable checkbox list of available profiles.",
        after_help = "Requires a TTY and `./.skm.toml` unless --user."
    )]
    UseProfiles {
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Add a profile to the active set and sync skill links
    #[command(
        name = "add-profile",
        after_help = "Requires `./.skm.toml` unless --user."
    )]
    AddProfile {
        /// Profile name
        profile: String,
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Remove a profile from the active set and sync skill links
    #[command(
        name = "remove-profile",
        after_help = "Requires `./.skm.toml` unless --user."
    )]
    RemoveProfile {
        /// Profile name
        profile: String,
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Choose target agents interactively
    #[command(
        name = "use-agents",
        long_about = "Choose which agents this setup places skills into.\n\n\
                      Opens a searchable checkbox list of available agents.",
        after_help = "Requires a TTY and `./.skm.toml` unless --user."
    )]
    UseAgents {
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Add a target agent to this setup
    #[command(
        name = "add-agent",
        after_help = "Requires `./.skm.toml` unless --user."
    )]
    AddAgent {
        /// Target agent
        agent: Agent,
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Remove a target agent from this setup
    #[command(
        name = "remove-agent",
        after_help = "Requires `./.skm.toml` unless --user."
    )]
    RemoveAgent {
        /// Target agent
        agent: Agent,
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Tear down this project's skm setup (`.skm.toml` and store-owned links)
    #[command(
        long_about = "Remove `./.skm.toml`, unwire store-owned skill links in every known \
                      project agent directory, and drop the managed git exclude block.\n\n\
                      Does not delete the skill store, profiles, or project/hand-installed \
                      skills. Requires `./.skm.toml` in the current directory.",
        after_help = "Automation:\n  Non-interactive use requires --force. Use --dry-run to \
                      preview without writing."
    )]
    Destroy {
        /// Destroy without confirmation (required when stdin is not a TTY)
        #[arg(long)]
        force: bool,
    },
    /// Refresh skill links without changing the active profiles
    #[command(
        after_help = "Requires `./.skm.toml` unless --user. Reconciles agent symlinks only; run \
                      `skm pack pull` first to update remote packs. Warns on invalid SKILL.md \
                      frontmatter; pass --strict to fail."
    )]
    Sync {
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
        /// Fail when SKILL.md frontmatter is invalid (default: warn)
        #[arg(long)]
        strict: bool,
    },
    /// Show target agents, active profiles, linked skills, and name conflicts
    #[command(
        long_about = "Read-only report of this project's skill wiring.\n\n\
                      Prints every target agent, the active profiles, Linked store-owned symlinks \
                      that match the merged profile set, and Conflicts where a profile skill is \
                      blocked by a non-skm entry at that name.\n\n\
                      Does not create or repair links. Missing or broken links are not listed; \
                      use `skm doctor`.",
        after_help = "Requires `./.skm.toml` unless --user. Supports --json."
    )]
    Status {
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// List skills and profiles in the store
    Ls {
        /// List profiles only (same as `skm profile ls`)
        #[arg(short = 'p', long = "profile", conflicts_with = "skill")]
        profile: bool,
        /// List skills only (same as `skm skill ls`)
        #[arg(short = 's', long = "skill", conflicts_with = "profile")]
        skill: bool,
    },
    /// Refresh the on-disk skill index
    Scan,
    /// Search indexed skill IDs and descriptions
    #[command(after_help = "All terms must match, case-insensitively. Supports --json.")]
    Search {
        /// Terms to find in the skill ID or description
        #[arg(required = true, num_args = 1..)]
        query: Vec<String>,
    },
    /// Read-only health report for the store, profiles, and skill links
    Doctor {
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Write a reproducible lockfile (`skm.lock`) with active skills and remote commits
    #[command(
        after_help = "Requires `./.skm.toml` unless --user. Pass `--output -` to write TOML to stdout."
    )]
    Freeze {
        /// Output lockfile path (default: `skm.lock`; `-` for stdout)
        #[arg(short = 'o', long, default_value = freeze::DEFAULT_LOCKFILE)]
        output: PathBuf,
        /// Use `~/.skm.toml` even when `./.skm.toml` exists
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Manage skill packs (local and remote collections)
    Pack {
        #[command(subcommand)]
        action: PackAction,
    },
}

#[derive(Subcommand, Debug)]
pub enum PackAction {
    /// Copy or move local skills into the store
    #[command(
        after_help = "Skill trees auto-create a pack named after the source directory; use \
                      `--pack` to override. `--as` names a single skill only."
    )]
    Import {
        /// Path to the skill directory or tree
        dir: PathBuf,
        /// Copy the skill into the store (default; keeps the original)
        #[arg(long, conflicts_with = "move_")]
        copy: bool,
        /// Move the skill into the store (removes the original)
        #[arg(long = "move", conflicts_with = "copy")]
        move_: bool,
        /// Name to use in the store (single-skill imports only; skill trees use `--pack`)
        #[arg(long = "as", alias = "as-name")]
        as_name: Option<String>,
        /// Pack name for a local collection
        #[arg(long)]
        pack: Option<String>,
        /// Fail when SKILL.md frontmatter is invalid (default: warn)
        #[arg(long)]
        strict: bool,
    },
    /// Clone and register a git repository as a remote pack
    #[command(
        after_help = "Accepts owner/repo shorthand (GitHub), `github:owner/repo`, HTTPS/SSH URLs, or a local path."
    )]
    Add {
        /// Repository reference (`owner/repo`, URL, or path)
        #[arg(value_name = "REF")]
        r#ref: String,
        /// Library pack name and skill-id prefix (default: repo basename)
        #[arg(long)]
        pack: Option<String>,
        /// Branch, tag, or commit to check out (default: repository default branch)
        #[arg(long)]
        pin: Option<String>,
        /// Fail when SKILL.md frontmatter is invalid (default: warn)
        #[arg(long)]
        strict: bool,
    },
    /// Pull remote packs and refresh library symlinks (no agent symlink changes)
    #[command(after_help = "Supports --dry-run to preview pulls without running git.")]
    Pull {
        /// Pull only this remote pack
        name: Option<String>,
    },
    /// Pin a remote pack to a branch, tag, or commit (or show/clear the pin)
    #[command(
        after_help = "With no REF: print the current pin. Use --clear to track the default branch again."
    )]
    Pin {
        /// Remote pack name
        name: String,
        /// Branch, tag, or commit
        #[arg(value_name = "REF")]
        r#ref: Option<String>,
        /// Stop pinning; track the repository default branch on pull
        #[arg(long)]
        clear: bool,
    },
    /// Browse the skills.sh leaderboard and register selected repositories
    #[command(
        after_help = "Fetches skills.sh (JSON API with HTML fallback). Requires a TTY. \
                      Already registered GitHub repos are marked and skipped on add."
    )]
    Browse {
        /// Fail when SKILL.md frontmatter is invalid (default: warn)
        #[arg(long)]
        strict: bool,
    },
    /// List registered packs (local and remote)
    #[command(after_help = "Supports --json.")]
    Ls,
    /// Show pack details and linked skills
    Show {
        /// Pack name
        name: String,
    },
    /// Rename a pack (updates library paths and profile skill ids)
    Rename {
        /// Current pack name
        old_name: String,
        /// New pack name
        new_name: String,
    },
    /// Remove a pack from the store
    #[command(
        after_help = "Refuses when profiles reference skills under this pack unless --force. \
                      Off-TTY removal requires --force."
    )]
    Rm {
        /// Pack name
        name: String,
        /// Remove even when profiles reference skills under this pack
        #[arg(long)]
        force: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum ProfileAction {
    /// Choose skills for a profile (interactive; creates the profile if missing)
    Setup {
        /// Profile name
        name: String,
    },
    /// Choose which profiles this one inherits skills from (interactive; creates the profile if missing)
    #[command(
        long_about = "Pick the profiles whose skills this profile also includes, and which it \
                      therefore `extends`. Creates the profile if it does not exist, like \
                      `setup`.\n\n\
                      `extends` is a live reference: the skill list is flattened when the \
                      profile is synced, so later edits to a base profile apply here too. \
                      Profiles that already extend this one are not offered, since that would \
                      create a cycle.",
        after_help = "Chains are limited to 8 levels deep. Use `skm profile show` to see which \
                      profile each skill comes from."
    )]
    Extend {
        /// Profile name
        name: String,
    },
    /// List profile names
    Ls,
    /// Show skills in a profile
    #[command(
        long_about = "List the skills a profile resolves to, including everything it inherits \
                      through `extends`. Inherited skills are marked `(from <profile>)`.\n\n\
                      With --tree, print the extend graph instead: skills nest under the profile \
                      that declares them, and `(*)` marks a profile subtree or skill already \
                      accounted for above and so not counted twice. --tree \
                      also renders a broken graph, marking each `(cycle)`, `(not found)`, \
                      `(too deep)` or `(unreadable)` in place, then exits with the same code the \
                      flat listing would.",
        after_help = "Stdout is one skill per line; --tree replaces that with the tree and its \
                      skill count."
    )]
    Show {
        /// Profile name
        name: String,
        /// Print the extend graph as a tree instead of a flat skill list
        #[arg(long)]
        tree: bool,
        /// Use user-level config when checking which profile is active
        #[arg(short = 'u', long)]
        user: bool,
    },
    /// Remove a profile
    Rm {
        /// Profile name
        name: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum SkillAction {
    /// List enabled skills in the store
    Ls,
    /// Choose which store skills are enabled (interactive; all enabled by default)
    Setup,
    /// Permanently remove a skill from the store
    #[command(
        long_about = "Permanently remove a skill from the store and update profiles that \
                      reference it.",
        after_help = "Automation:\n  Non-interactive use requires --force. Use --dry-run to \
                      inspect the affected profiles and links first."
    )]
    Rm {
        /// Store skill ID to remove
        id: String,
        /// Remove without confirmation (required when stdin is not a TTY)
        #[arg(long)]
        force: bool,
    },
    /// Validate SKILL.md frontmatter against the Agent Skills spec
    #[command(
        long_about = "Check a skill directory (or SKILL.md) against the Agent Skills \
                      frontmatter rules: required fields, name/directory match, and length \
                      limits.",
        after_help = "Supports --json for CI. Exit 0 when valid, 1 when invalid."
    )]
    Validate {
        /// Skill directory, SKILL.md file, or store skill ID
        path: PathBuf,
    },
}
