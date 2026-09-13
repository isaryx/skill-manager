mod common;

use predicates::prelude::*;
use tempfile::TempDir;

use common::*;

#[test]
fn agent_help_documents_skills_directory_per_agent() {
    skm().args(["init", "--help"]).assert().success().stdout(
        predicate::str::contains(".claude/skills")
            .and(predicate::str::contains(".cursor/skills"))
            .and(predicate::str::contains(".agents/skills"))
            .and(predicate::str::contains(".gemini/skills"))
            .and(predicate::str::contains(".github/skills")),
    );
}

#[test]
fn root_help_documents_workflow_and_automation() {
    skm().arg("-h").assert().success().stdout(
        predicate::str::contains("one local store")
            .and(predicate::str::contains("skm init --agent claude-code"))
            .and(predicate::str::contains("SKM_STORE"))
            .and(predicate::str::contains("--json"))
            .and(predicate::str::contains("Pass --help")),
    );

    skm().arg("--help").assert().success().stdout(
        predicate::str::contains("canonical skill directories in a store")
            .and(predicate::str::contains("symlink"))
            .and(predicate::str::contains("skm init --agent claude-code"))
            .and(predicate::str::contains("SKM_STORE"))
            .and(predicate::str::contains("Exit codes"))
            .and(predicate::str::contains(
                "`sync`, `pack pull`, `add-profile`, `remove-profile`, `skill rm`, `destroy` only",
            ))
            .and(predicate::str::contains(
                "--dry-run works with `sync`, `pack pull`, `add-profile`, `remove-profile`, `skill rm`, and `destroy`",
            ))
            .and(predicate::str::contains(
                "https://github.com/isaryx/skill-manager",
            )),
    );
}

#[test]
fn root_help_groups_project_and_store_commands() {
    skm().arg("--help").assert().success().stdout(
        predicate::str::contains("PROJECT COMMANDS")
            .and(predicate::str::contains("STORE COMMANDS"))
            .and(predicate::str::contains("  init"))
            .and(predicate::str::contains("  pack"))
            .and(predicate::str::contains("  search"))
            .and(predicate::str::contains(
                "Project commands require `./.skm.toml`",
            )),
    );
}

#[test]
fn command_help_documents_non_interactive_requirements() {
    skm()
        .args(["init", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "For non-interactive use, pass --agent",
        ));

    skm()
        .args(["skill", "rm", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Non-interactive use requires --force",
        ));

    skm()
        .args(["add-profile", "--help"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("<PROFILE>")
                .and(predicate::str::contains("Requires `./.skm.toml`"))
                .and(predicate::str::contains("--user")),
        );

    skm()
        .args(["add-agent", "--help"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("<AGENT>")
                .and(predicate::str::contains("Requires `./.skm.toml`"))
                .and(predicate::str::contains("--user")),
        );
}

#[test]
fn profile_extend_help_says_it_creates_a_missing_profile() {
    skm()
        .args(["profile", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "extend  Choose which profiles this one inherits skills from (interactive; creates the profile if missing)",
        ));
}

#[test]
fn use_agents_help_documents_tty_and_project_setup_requirement() {
    skm()
        .args(["use-agents", "--help"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("Requires a TTY")
                .and(predicate::str::contains("`./.skm.toml`"))
                .and(predicate::str::contains("--user")),
        );
}

#[test]
fn sync_help_documents_project_setup_requirement() {
    skm().args(["sync", "--help"]).assert().success().stdout(
        predicate::str::contains("Requires `./.skm.toml`")
            .and(predicate::str::contains("--user"))
            .and(predicate::str::contains("pack pull")),
    );
}

#[test]
fn status_help_documents_read_only_report() {
    skm().args(["status", "--help"]).assert().success().stdout(
        predicate::str::contains("Read-only")
            .and(predicate::str::contains("non-skm"))
            .and(predicate::str::contains("Requires `./.skm.toml`"))
            .and(predicate::str::contains("--json")),
    );
}

#[test]
fn legacy_commands_removed() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_project(home.path(), store.path());

    for args in [
        &["import", "./skill", "--copy"][..],
        &["repo", "ls"][..],
        &["update"][..],
        &["init", "user"][..],
        &["init", "project"][..],
        &["init", "store"][..],
        &["profile", "add", "infra", "docx"][..],
        &["skills", "ls"][..],
        &["add", "./docx", "--copy"][..],
        &["use", "work"][..],
        &["group", "create", "devops"][..],
    ] {
        with_env(home.path(), store.path())
            .args(args)
            .assert()
            .failure()
            .code(2);
    }

    skm()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("[alias: add]").not());
}

#[test]
fn verbose_includes_error_context_chain() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["--verbose", "sync"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("syncing skills"));
}

#[test]
fn store_cli_flag_overrides_env() {
    let home = TempDir::new().unwrap();
    let env_store = TempDir::new().unwrap();
    let flag_store = TempDir::new().unwrap();

    with_env(home.path(), env_store.path())
        .args([
            "--store",
            flag_store.path().to_str().unwrap(),
            "init",
            "--agent",
            "claude-code",
        ])
        .assert()
        .success();

    assert!(flag_store.path().join(".skm").is_dir());
    assert!(!env_store.path().join(".skm").exists());
}

#[test]
fn store_uses_app_config_when_env_unset() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");
    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack", "import",
            src.path().join("docx").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success();

    skm()
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env_remove("SKM_STORE")
        .current_dir(home.path())
        .args(["skill", "ls"])
        .assert()
        .success()
        .stdout(predicate::str::contains("docx"));
}

#[test]
fn global_automation_flags_rejected_on_unsupported_commands() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["init", "--json"])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("--json"));

    with_env(home.path(), store.path())
        .args(["sync", "--json"])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("--json"));

    with_env(home.path(), store.path())
        .args(["sync", "--dry-run", "--json"])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("--dry-run"));
}

#[test]
fn no_color_disables_ansi_on_sync_progress() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args([
            "pack", "import",
            src.path().join("docx").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success();
    write_profile(store.path(), "work", &["docx"]);
    with_env(home.path(), store.path())
        .args(["add-profile", "work"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .env("NO_COLOR", "1")
        .args(["sync"])
        .assert()
        .success()
        .stderr(predicate::str::is_match(r"^[^\x1b]*$").unwrap());
}

#[test]
fn json_stdout_has_no_ansi_when_color_always() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["--color", "always", "doctor", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::is_match(r"^[^\x1b]*$").unwrap());
}

#[test]
fn json_failure_emits_error_envelope_on_stderr() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let bare = TempDir::new().unwrap();
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .current_dir(bare.path())
        .args(["--json", "sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("\"ok\":false"))
        .stderr(predicate::str::contains("\"code\":\"config.not_found\""));
}

#[test]
fn json_failure_emits_error_envelope_on_stderr() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let bare = TempDir::new().unwrap();
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .current_dir(bare.path())
        .args(["--json", "sync"])
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("\"ok\":false"))
        .stderr(predicate::str::contains("\"code\":\"config.not_found\""));
}
