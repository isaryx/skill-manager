mod common;

use std::fs;

use predicates::prelude::*;
use tempfile::TempDir;

use common::*;

#[test]
fn init_creates_store_and_setup() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    assert!(store.path().join(".skm/profiles").is_dir());
    assert!(store.path().join(".skm/meta").is_dir());
    assert!(store.path().join(".skm/index.db").is_file());
    assert!(home.path().join(".skm.toml").is_file());
    assert!(!fs::read_to_string(home.path().join(".skm.toml"))
        .unwrap()
        .contains("[store]"));

    let config = fs::read_to_string(app_config_path(home.path())).unwrap();
    assert!(config.contains(&store.path().to_string_lossy().to_string()));
}

#[test]
fn init_reuses_valid_store() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_project(home.path(), store.path());
    write_skill(store.path(), "keep-me");

    let project = TempDir::new().unwrap();
    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    assert!(store.path().join("keep-me/SKILL.md").is_file());
    assert!(project.path().join(".skm.toml").is_file());
}

#[test]
fn init_rejects_invalid_store() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    fs::create_dir_all(store.path().join(".skm")).unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid skill store"));
}

#[test]
fn init_refuses_overwrite_without_force() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .failure()
        .stderr(
            predicate::str::contains(".skm.toml")
                .and(predicate::str::contains("use-agents"))
                .and(predicate::str::contains("use-profiles")),
        );
}

/// Off-TTY `init` without `--agent` would otherwise fail with NotATty from the picker. The
/// existing-setup check has to win so a second `init` never opens that list.
#[test]
fn init_refuses_existing_setup_before_prompting_for_agents() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["init"])
        .assert()
        .failure()
        .stderr(
            predicate::str::contains("already exists")
                .and(predicate::str::contains("use-agents"))
                .and(predicate::str::contains("TTY").not()),
        );
}

#[test]
fn init_force_overwrites() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "cursor"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["init", "--force", "--agent", "claude-code"])
        .assert()
        .success();

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("claude-code"));
    assert!(!content.contains("cursor"));
}

#[test]
fn init_force_preserves_active_profile() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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
        .args(["init", "--force", "--agent", "cursor"])
        .assert()
        .success();

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("active = [\"work\"]"));
    assert!(content.contains("cursor"));
    assert!(!content.contains("claude-code"));
}

#[test]
fn init_writes_skm_toml_in_cwd() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--agent", "cursor"])
        .assert()
        .success();

    assert!(project.path().join(".skm.toml").is_file());
}

#[test]
fn init_requires_tty_without_agents() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("TTY"));
}

#[test]
fn init_fails_when_agent_skills_dir_not_empty_without_accept_flag() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    let skill = home.path().join(".claude").join("skills").join("tdd");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# tdd\n").unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("accept-existing-skills"));
}

#[test]
fn init_succeeds_with_accept_existing_skills_flag() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    let skill = home.path().join(".claude").join("skills").join("tdd");
    fs::create_dir_all(&skill).unwrap();
    fs::write(skill.join("SKILL.md"), "# tdd\n").unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code", "--accept-existing-skills"])
        .assert()
        .success();

    assert!(home.path().join(".skm.toml").is_file());
}

#[test]
fn init_succeeds_when_agent_skills_dir_empty() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    fs::create_dir_all(home.path().join(".claude").join("skills")).unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();
}

#[test]
fn add_agent_appends_to_setup_file() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "target agents: claude-code, cursor",
        ));

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("cursor"));
    assert!(content.contains("claude-code"));
}

#[test]
fn setup_agents_reports_unchanged_agent() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "cursor"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .success()
        .stderr(predicate::str::contains("target agents unchanged: cursor"));
}

#[test]
fn setup_agents_requires_project_setup_in_foreign_dir() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    let mut cmd = skm();
    cmd.env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("SKM_STORE", store.path())
        .current_dir(project.path());

    cmd.args(["add-agent", "cursor"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(".skm.toml"));
}

#[test]
fn setup_agents_requires_setup_file() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(".skm.toml"));
}

#[test]
fn setup_agents_requires_tty_without_agents() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["use-agents"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("TTY"));
}

#[test]
fn setup_agents_rejects_invalid_agent() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["add-agent", "windsurf"])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("invalid"));
}

#[test]
fn setup_agents_preserves_active_profile() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "demo");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("demo").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success();
    write_profile(store.path(), "work", &["demo"]);
    with_env(home.path(), store.path())
        .args(["add-profile", "work"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .success();

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("active = [\"work\"]"));
    assert!(content.contains("cursor"));
}

#[test]
fn setup_agents_does_not_persist_on_sync_failure() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");
    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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

    write_profile(store.path(), "work", &["nope"]);

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not found in store"));

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("claude-code"));
    assert!(!content.contains("cursor"));
}

#[test]
fn setup_agents_cleans_up_old_agent_symlinks() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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

    let old_link = home.path().join(".claude/skills/docx");
    assert!(
        fs::symlink_metadata(&old_link).is_ok(),
        "expected use-profiles to wire the claude-code symlink first"
    );

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .success();
    with_env(home.path(), store.path())
        .args(["remove-agent", "claude-code"])
        .assert()
        .success();

    assert!(
        fs::symlink_metadata(&old_link).is_err(),
        "expected remove-agent to drop the old agent's symlink at {}, but it is still present",
        old_link.display()
    );
}

#[test]
fn init_dedupes_duplicate_agents_in_config() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "generic"])
        .assert()
        .success();
    fs::write(
        home.path().join(".skm.toml"),
        "version = 1\n[placement]\nagents = [\"generic\", \"generic\"]\n",
    )
    .unwrap();

    activate_docx(home.path(), store.path());

    assert!(agent_link(home.path(), ".agents", "docx").is_symlink());
    let output = with_env(home.path(), store.path())
        .args(["status", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["agents"].as_array().unwrap().len(), 1);
    assert_eq!(json["agents"][0]["agent"], "generic");
}

#[test]
fn init_rejects_unknown_agent_at_parse_time() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "windsurf"])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("windsurf"));
}

#[test]
fn generic_agent_places_into_agents_skills() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    with_env(home.path(), store.path())
        .args(["init", "--agent", "generic"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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

    assert!(home.path().join(".agents/skills/docx").is_symlink());
}

#[test]
fn init_copilot_cli_uses_github_skills_dir() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--agent", "copilot-cli"])
        .assert()
        .success();

    let content = fs::read_to_string(project.path().join(".skm.toml")).unwrap();
    assert!(content.contains("copilot-cli"));
}

#[test]
fn copilot_cli_places_symlinks_under_github_skills() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    with_env(home.path(), store.path())
        .args(["init", "--agent", "copilot-cli"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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

    let link = home.path().join(".github/skills/docx");
    assert!(link.is_symlink());
}

#[test]
fn gemini_cli_places_symlinks_under_gemini_skills() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    with_env(home.path(), store.path())
        .args(["init", "--agent", "gemini-cli"])
        .assert()
        .success();
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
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

    assert!(home.path().join(".gemini/skills/docx").is_symlink());
}

#[test]
fn antigravity_places_symlinks_under_agents_skills_and_gemini_config_for_user() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "docx");

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--agent", "antigravity"])
        .assert()
        .success();

    let content = fs::read_to_string(project.path().join(".skm.toml")).unwrap();
    assert!(content.contains("antigravity"));

    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("docx").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success();
    write_profile(store.path(), "work", &["docx"]);
    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["add-profile", "work"])
        .assert()
        .success();

    assert!(project.path().join(".agents/skills/docx").is_symlink());

    // User-level Antigravity skills live under ~/.gemini/config/skills.
    fs::write(
        home.path().join(".skm.toml"),
        "version = 1\n[placement]\nagents = [\"antigravity\"]\n[profile]\nactive = [\"work\"]\n",
    )
    .unwrap();
    with_env(home.path(), store.path())
        .args(["sync", "--user"])
        .assert()
        .success();

    assert!(home.path().join(".gemini/config/skills/docx").is_symlink());
}

#[test]
fn init_accepts_repeated_agent_flags_and_links_into_each() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code", "--agent", "cursor"])
        .assert()
        .success();

    assert!(setup_body(home.path()).contains("agents = [\"claude-code\", \"cursor\"]"));

    activate_docx(home.path(), store.path());

    assert!(agent_link(home.path(), ".claude", "docx").is_symlink());
    assert!(agent_link(home.path(), ".cursor", "docx").is_symlink());
}

#[test]
fn init_accepts_comma_separated_agents() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code,gemini-cli"])
        .assert()
        .success();

    assert!(setup_body(home.path()).contains("agents = [\"claude-code\", \"gemini-cli\"]"));
}

#[test]
fn init_drops_a_repeated_agent() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "cursor", "--agent", "cursor"])
        .assert()
        .success();

    assert!(setup_body(home.path()).contains("agents = [\"cursor\"]"));
}

#[test]
fn setup_agents_adds_an_agent_and_syncs_into_its_directory() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();
    activate_docx(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["add-agent", "cursor"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "target agents: claude-code, cursor",
        ));

    assert!(agent_link(home.path(), ".claude", "docx").is_symlink());
    assert!(agent_link(home.path(), ".cursor", "docx").is_symlink());
}

#[test]
fn setup_agents_unwires_only_the_dropped_agent() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code,cursor"])
        .assert()
        .success();
    activate_docx(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["remove-agent", "claude-code"])
        .assert()
        .success();

    let dropped = agent_link(home.path(), ".claude", "docx");
    assert!(
        fs::symlink_metadata(&dropped).is_err(),
        "expected the dropped agent's link at {} to be removed",
        dropped.display()
    );
    assert!(agent_link(home.path(), ".cursor", "docx").is_symlink());
    assert!(setup_body(home.path()).contains("agents = [\"cursor\"]"));
}

/// Dropping an agent needs no sync: the directories that remain are already wired.
#[test]
fn setup_agents_skips_sync_when_only_dropping_agents() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code,cursor"])
        .assert()
        .success();
    activate_docx(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["remove-agent", "claude-code"])
        .assert()
        .success()
        .stderr(predicate::str::contains("syncing skills").not());
}

#[test]
fn remove_agent_errors_when_not_a_target() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["remove-agent", "cursor"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("is not a target"));
}

#[test]
fn remove_agent_errors_when_removing_the_last_agent() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["remove-agent", "claude-code"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("last target agent"))
        .stderr(predicate::str::contains("updating setup").not());

    let content = fs::read_to_string(home.path().join(".skm.toml")).unwrap();
    assert!(content.contains("claude-code"));
}

#[test]
fn init_user_writes_home_skm_toml_without_touching_project() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--user", "--agent", "claude-code"])
        .assert()
        .success();

    assert!(home.path().join(".skm.toml").is_file());
    assert!(!project.path().join(".skm.toml").exists());
}

#[test]
fn freeze_writes_lockfile_and_supports_stdout() {
    let home = TempDir::new().unwrap();
    let project = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["init", "--agent", "claude-code"])
        .assert()
        .success();

    let skill_dir = store.path().join("alpha");
    fs::create_dir_all(&skill_dir).unwrap();
    fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: alpha\ndescription: Alpha skill.\n---\n",
    )
    .unwrap();
    write_profile(store.path(), "work", &["alpha"]);

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["add-profile", "work"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["freeze"])
        .assert()
        .success();

    let lock = fs::read_to_string(project.path().join("skm.lock")).unwrap();
    assert!(lock.contains("version = 1"));
    assert!(lock.contains("claude-code"));
    assert!(lock.contains("work"));
    assert!(lock.contains("alpha"));

    with_env(home.path(), store.path())
        .current_dir(project.path())
        .args(["freeze", "--output", "-"])
        .assert()
        .success()
        .stdout(predicate::str::contains("version = 1"))
        .stdout(predicate::str::contains("alpha"));
}
