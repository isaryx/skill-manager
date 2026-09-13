mod common;

use std::fs;

use predicates::prelude::*;
use tempfile::TempDir;

use common::{agent_link, git_available, init_project, with_env, write_profile, write_skill};

/// Store commands must not require `./.skm.toml` in the current directory.
#[test]
fn store_commands_work_without_project_setup() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let bare = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .current_dir(bare.path())
        .args(["pack", "import", src.path().join("solo").to_str().unwrap()])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .current_dir(bare.path())
        .args(["profile", "ls"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .current_dir(bare.path())
        .args(["scan"])
        .assert()
        .success();
}

/// Project reconcile commands must refuse to run without `./.skm.toml`.
#[test]
fn project_sync_requires_project_setup() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let bare = TempDir::new().unwrap();

    init_project(home.path(), store.path());

    for args in [
        &["sync"][..],
        &["add-profile", "work"][..],
        &["status"][..],
    ] {
        with_env(home.path(), store.path())
            .current_dir(bare.path())
            .args(args)
            .assert()
            .failure()
            .stderr(predicate::str::contains(".skm.toml"));
    }
}

/// `pack import` updates the store only; agent wiring is a project concern.
#[test]
fn pack_import_does_not_wire_agent_symlinks() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());
    write_profile(store.path(), "work", &["solo"]);

    with_env(home.path(), store.path())
        .args(["pack", "import", src.path().join("solo").to_str().unwrap()])
        .assert()
        .success();

    assert!(!agent_link(home.path(), ".claude", "solo").exists());

    with_env(home.path(), store.path())
        .args(["add-profile", "work"])
        .assert()
        .success();

    assert!(agent_link(home.path(), ".claude", "solo").is_symlink());
}

/// `pack pull` refreshes the library but does not reconcile agent directories.
#[test]
fn pack_pull_does_not_wire_new_skills_to_agents() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = TempDir::new().unwrap();

    fs::create_dir_all(fixture.path().join("skills/deploy")).unwrap();
    fs::write(
        fixture.path().join("skills/deploy/SKILL.md"),
        "---\nname: deploy\ndescription: deploy skill\n---\n\n# deploy\n",
    )
    .unwrap();
    common::git_init(fixture.path());
    common::git(fixture.path(), &["config", "user.email", "test@example.com"]);
    common::git(fixture.path(), &["config", "user.name", "test"]);
    common::git(fixture.path(), &["add", "."]);
    common::git(fixture.path(), &["commit", "-m", "init", "--quiet"]);

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture",
        ])
        .assert()
        .success();

    write_profile(store.path(), "work", &["fixture/deploy"]);
    with_env(home.path(), store.path())
        .args(["add-profile", "work"])
        .assert()
        .success();
    assert!(agent_link(home.path(), ".claude", "deploy").is_symlink());

    fs::create_dir_all(fixture.path().join("skills/scan")).unwrap();
    fs::write(
        fixture.path().join("skills/scan/SKILL.md"),
        "---\nname: scan\ndescription: scan skill\n---\n\n# scan\n",
    )
    .unwrap();
    common::git(fixture.path(), &["add", "."]);
    common::git(fixture.path(), &["commit", "-m", "add scan", "--quiet"]);

    write_profile(store.path(), "scan", &["fixture/scan"]);
    with_env(home.path(), store.path())
        .args(["pack", "pull", "fixture"])
        .assert()
        .success();

    assert!(!agent_link(home.path(), ".claude", "scan").exists());
}

/// Global automation flags stay scoped to the commands that implement them.
#[test]
fn global_flags_rejected_on_unsupported_pack_subcommands() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args([
            "--json",
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("--json"));

    with_env(home.path(), store.path())
        .args([
            "--dry-run",
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
        ])
        .assert()
        .failure()
        .code(2)
        .stderr(predicate::str::contains("--dry-run"));
}

#[test]
fn pack_import_defaults_to_copy_without_flags() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["pack", "import", src.path().join("solo").to_str().unwrap()])
        .assert()
        .success();

    assert!(src.path().join("solo/SKILL.md").is_file());
    assert!(store.path().join("solo/SKILL.md").is_file());
}
