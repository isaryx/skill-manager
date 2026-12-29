mod common;

use std::fs;
use std::process::Command as ProcessCommand;

use predicates::prelude::*;
use tempfile::TempDir;

use common::{git_available, git_init, init_project, with_env, write_profile};

fn git(repo: &std::path::Path, args: &[&str]) {
    let status = ProcessCommand::new("git")
        .current_dir(repo)
        .env("PRE_COMMIT_ALLOW_NO_CONFIG", "1")
        .args(args)
        .status()
        .expect("git spawn");
    assert!(
        status.success(),
        "git {:?} failed in {}",
        args,
        repo.display()
    );
}

fn init_store(home: &std::path::Path, store: &std::path::Path) {
    with_env(home, store)
        .args(["init", "--agent", "claude-code", "--force"])
        .assert()
        .success();
}

fn write_skill_md(dir: &std::path::Path, name: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: Remote fixture skill {name}.\n---\n\n# {name}\n"),
    )
    .unwrap();
}

fn create_fixture_repo() -> TempDir {
    let repo = TempDir::new().unwrap();
    write_skill_md(&repo.path().join("skills/deploy"), "deploy");
    write_skill_md(&repo.path().join("skills/lint"), "lint");
    git_init(repo.path());
    git(repo.path(), &["config", "user.email", "test@example.com"]);
    git(repo.path(), &["config", "user.name", "test"]);
    git(repo.path(), &["add", "."]);
    git(repo.path(), &["commit", "-m", "init skills", "--quiet"]);
    repo
}

fn remote_checkout_dir(store: &std::path::Path, alias: &str) -> std::path::PathBuf {
    let registry = store.join(".skm/packs").join(format!("{alias}.toml"));
    let content = fs::read_to_string(registry).unwrap();
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("checkout = ") {
            let rel = rest.trim().trim_matches('"');
            return store.join(".skm").join(rel);
        }
    }
    panic!("checkout not found for remote `{alias}`");
}

#[test]
fn pack_add_clones_local_path_and_lists_skills() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();

    init_store(home.path(), store.path());

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/deploy"))
        .stdout(predicate::str::contains("fixture/lint"));

    with_env(home.path(), store.path())
        .args(["ls", "-s", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"fixture/deploy\""))
        .stdout(predicate::str::contains("\"fixture/lint\""));

    let link = store.path().join("fixture/deploy");
    assert!(link.is_symlink());
    assert!(link.join("SKILL.md").is_file());

    assert!(!home.path().join(".claude/skills/deploy").exists());
}

#[test]
fn pack_add_reports_already_registered_for_same_url() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "already registered as pack `fixture`",
        ))
        .stdout(predicate::str::contains("fixture/deploy"));
}

#[test]
fn pack_add_reports_existing_alias_when_url_already_registered() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture-a",
        ])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture-b",
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "already registered as pack `fixture-a`",
        ));
}

#[test]
fn add_profile_wires_remote_skill_after_pack_pull() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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

    write_skill_md(&fixture.path().join("skills/scan"), "scan");
    git(fixture.path(), &["add", "."]);
    git(fixture.path(), &["commit", "-m", "add scan", "--quiet"]);

    write_profile(store.path(), "scan-only", &["fixture/scan"]);
    with_env(home.path(), store.path())
        .args(["pack", "pull", "fixture"])
        .assert()
        .success();
    with_env(home.path(), store.path())
        .args(["add-profile", "scan-only"])
        .assert()
        .success();

    let agent_link = home.path().join(".claude/skills/scan");
    assert!(agent_link.is_symlink());
}

#[test]
fn pack_pull_removes_library_symlink_when_skill_deleted_upstream() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    fs::remove_dir_all(fixture.path().join("skills/lint")).unwrap();
    git(fixture.path(), &["add", "-A", "."]);
    git(fixture.path(), &["commit", "-m", "remove lint", "--quiet"]);

    with_env(home.path(), store.path())
        .args(["pack", "pull"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["ls", "-s"])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/lint").not());
}

#[test]
fn pack_pull_removes_stale_library_symlink_when_checkout_skill_deleted_locally() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    fs::remove_dir_all(remote_checkout_dir(store.path(), "fixture").join("skills/lint")).unwrap();

    with_env(home.path(), store.path())
        .args(["pack", "pull"])
        .assert()
        .success();

    assert!(!store.path().join("fixture/lint").exists());
    assert!(store.path().join("fixture/deploy").is_symlink());
}

#[test]
fn pack_ls_json_lists_registered_remote() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    let output = with_env(home.path(), store.path())
        .args(["pack", "ls", "--json"])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let json: serde_json::Value = serde_json::from_slice(&output).unwrap();
    let pack = &json["packs"][0];
    assert_eq!(pack["name"], "fixture");
    assert_eq!(pack["skill_count"], 2);
}

#[test]
fn profile_and_sync_wire_remote_skills() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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

    let agent_link = home.path().join(".claude/skills/deploy");
    assert!(agent_link.is_symlink());
    assert!(agent_link.join("SKILL.md").is_file());

    with_env(home.path(), store.path())
        .args(["status", "--json"])
        .assert()
        .success()
        .stdout(predicate::str::contains("\"source_type\":\"remote\""));
}

#[test]
fn pack_pull_fetches_new_upstream_skill() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    write_skill_md(&fixture.path().join("skills/scan"), "scan");
    git(fixture.path(), &["add", "."]);
    git(fixture.path(), &["commit", "-m", "add scan", "--quiet"]);

    with_env(home.path(), store.path())
        .args(["pack", "pull"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["ls", "-s"])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/scan"));
}

#[test]
fn pack_rm_removes_checkout_and_library_symlinks() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    let checkout = remote_checkout_dir(store.path(), "fixture");

    with_env(home.path(), store.path())
        .args(["pack", "rm", "fixture", "--force"])
        .assert()
        .success();

    assert!(!store.path().join("fixture/deploy").exists());
    assert!(!checkout.exists());
    assert!(!store.path().join(".skm/packs/fixture.toml").exists());
}

#[test]
fn pack_rm_refuses_when_profile_references_skills() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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
        .args(["pack", "rm", "fixture"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("referenced by profiles"));
}

#[test]
fn pack_rm_force_removes_profile_refs() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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
        .args(["pack", "rm", "fixture", "--force"])
        .assert()
        .success()
        .stderr(predicate::str::contains("updated profiles: work"));

    let profile = fs::read_to_string(store.path().join(".skm/profiles/work.toml")).unwrap();
    assert!(!profile.contains("fixture/deploy"));

    with_env(home.path(), store.path())
        .args(["doctor"])
        .assert()
        .stdout(predicate::str::contains("profile.missing_ref").not());
}

#[test]
fn import_github_rejects_local_import_path() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_store(home.path(), store.path());

    for args in [
        &["pack", "import", "github:owner/repo", "--copy"][..],
        &[
            "pack",
            "import",
            "github:owner/repo",
            "--copy",
            "--as",
            "alias",
        ][..],
    ] {
        with_env(home.path(), store.path())
            .args(args)
            .assert()
            .failure()
            .stderr(predicate::str::contains("pack add"));
    }
}

#[test]
fn sync_does_not_git_pull() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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

    write_skill_md(&fixture.path().join("skills/new-skill"), "new-skill");
    git(fixture.path(), &["add", "."]);
    git(
        fixture.path(),
        &["commit", "-m", "add new-skill", "--quiet"],
    );

    with_env(home.path(), store.path())
        .args(["sync"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["ls", "-s"])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/new-skill").not());
}

#[test]
fn pack_add_with_pin_checks_out_ref() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

    git(fixture.path(), &["checkout", "-b", "pinned", "--quiet"]);
    write_skill_md(&fixture.path().join("skills/pinned-only"), "pinned-only");
    git(fixture.path(), &["add", "."]);
    git(fixture.path(), &["commit", "-m", "pinned skill", "--quiet"]);
    git(fixture.path(), &["checkout", "-", "--quiet"]);

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture",
            "--pin",
            "pinned",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/pinned-only"));

    with_env(home.path(), store.path())
        .args(["pack", "pin", "fixture"])
        .assert()
        .success()
        .stdout(predicate::str::contains("pinned"));
}

#[test]
fn pack_pin_clear_drops_branch_only_skills() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

    git(fixture.path(), &["checkout", "-b", "pinned", "--quiet"]);
    write_skill_md(&fixture.path().join("skills/pinned-only"), "pinned-only");
    git(fixture.path(), &["add", "."]);
    git(fixture.path(), &["commit", "-m", "pinned skill", "--quiet"]);
    git(fixture.path(), &["checkout", "-", "--quiet"]);

    with_env(home.path(), store.path())
        .args([
            "pack",
            "add",
            fixture.path().to_str().unwrap(),
            "--pack",
            "fixture",
            "--pin",
            "pinned",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/pinned-only"));

    with_env(home.path(), store.path())
        .args(["pack", "pin", "fixture", "--clear"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["ls", "-s"])
        .assert()
        .success()
        .stdout(predicate::str::contains("fixture/pinned-only").not())
        .stdout(predicate::str::contains("fixture/deploy"));
}

#[test]
fn pack_add_writes_per_skill_sync_meta() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    let meta_path = store.path().join(".skm/meta/fixture/deploy.toml");
    assert!(
        meta_path.is_file(),
        "expected per-skill meta at {}",
        meta_path.display()
    );
    let body = fs::read_to_string(meta_path).unwrap();
    assert!(body.contains("source_type = \"remote\""));
    assert!(body.contains("commit = "));
    assert!(body.contains("synced_at = "));
}

#[test]
fn doctor_reports_stale_remote_skill_after_checkout_changes() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    let checkout = remote_checkout_dir(store.path(), "fixture");
    fs::write(
        checkout.join("skills/deploy/SKILL.md"),
        "---\nname: deploy\ndescription: Updated for stale doctor test.\n---\n\n# deploy\n",
    )
    .unwrap();
    git(
        checkout.as_path(),
        &["config", "user.email", "test@example.com"],
    );
    git(checkout.as_path(), &["config", "user.name", "test"]);
    git(checkout.as_path(), &["add", "."]);
    git(
        checkout.as_path(),
        &["commit", "-m", "change deploy", "--quiet"],
    );

    with_env(home.path(), store.path())
        .args(["doctor", "--json"])
        .assert()
        .failure()
        .stdout(predicate::str::contains("remote.stale"))
        .stdout(predicate::str::contains("recorded_commit"))
        .stdout(predicate::str::contains("current_commit"));

    with_env(home.path(), store.path())
        .args(["pack", "pull", "fixture"])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["doctor", "--json"])
        .assert()
        .stdout(predicate::str::contains("remote.stale").not());
}

#[test]
fn sync_updates_remote_skill_synced_at() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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

    let meta_path = store.path().join(".skm/meta/fixture/deploy.toml");
    let before = fs::read_to_string(&meta_path).unwrap();
    let tampered = before.replace("synced_at = \"", "synced_at = \"2000-01-01T00:00:00+00:00");
    fs::write(&meta_path, tampered).unwrap();

    with_env(home.path(), store.path())
        .args(["sync"])
        .assert()
        .success();

    let after = fs::read_to_string(&meta_path).unwrap();
    assert!(
        !after.contains("2000-01-01T00:00:00+00:00"),
        "sync should refresh synced_at in per-skill meta"
    );
    assert!(after.contains("synced_at = "));
}

#[test]
fn pack_rename_updates_library_ids_and_profiles() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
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
        .args(["pack", "rename", "fixture", "renamed-fixture"])
        .assert()
        .success();

    assert!(store.path().join("renamed-fixture/deploy").is_symlink());
    assert!(!store.path().join("fixture/deploy").exists());
    assert!(remote_checkout_dir(store.path(), "renamed-fixture").is_dir());

    with_env(home.path(), store.path())
        .args(["profile", "show", "work"])
        .assert()
        .success()
        .stdout(predicate::str::contains("renamed-fixture/deploy"));
}

#[cfg(unix)]
#[test]
fn pack_pull_records_refresh_error_when_checkout_contains_escaping_symlink() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    let checkout = remote_checkout_dir(store.path(), "fixture");
    let outside = store.path().join("outside-escape");
    let escaped = outside.join("deploy");
    fs::create_dir_all(&escaped).unwrap();
    fs::write(escaped.join("SKILL.md"), "# escaped\n").unwrap();
    fs::remove_file(checkout.join("skills/deploy/SKILL.md")).unwrap();
    fs::remove_dir(checkout.join("skills/deploy")).unwrap();
    std::os::unix::fs::symlink(&escaped, checkout.join("skills/deploy")).unwrap();
    git(
        checkout.as_path(),
        &["config", "user.email", "test@example.com"],
    );
    git(checkout.as_path(), &["config", "user.name", "test"]);
    git(checkout.as_path(), &["add", "."]);
    git(
        checkout.as_path(),
        &["commit", "-m", "add escaping symlink", "--quiet"],
    );

    let index_before = fs::read(store.path().join(".skm/index.db")).unwrap();

    with_env(home.path(), store.path())
        .args(["pack", "pull", "fixture"])
        .assert()
        .success();

    let registry = fs::read_to_string(store.path().join(".skm/packs/fixture.toml")).unwrap();
    assert!(
        registry.contains("last_pull_error"),
        "expected refresh failure to be recorded in pack registry:\n{registry}"
    );

    let index_after = fs::read(store.path().join(".skm/index.db")).unwrap();
    assert_eq!(
        index_before, index_after,
        "index should not rebuild when refresh fails after pull"
    );
}

#[test]
fn pack_browse_requires_tty() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    init_store(home.path(), store.path());

    with_env(home.path(), store.path())
        .args(["pack", "browse"])
        .assert()
        .failure()
        .code(1)
        .stderr(predicate::str::contains("TTY"));
}

#[test]
fn pack_show_and_pin_mutual_exclusion() {
    if !git_available() {
        return;
    }

    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let fixture = create_fixture_repo();
    init_store(home.path(), store.path());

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

    with_env(home.path(), store.path())
        .args(["pack", "show", "fixture"])
        .assert()
        .success()
        .stdout(predicate::str::contains("remote pack `fixture`"))
        .stdout(predicate::str::contains("fixture/deploy"))
        .stdout(predicate::str::contains("fixture/lint"));

    with_env(home.path(), store.path())
        .args(["pack", "pin", "fixture", "main", "--clear"])
        .assert()
        .failure()
        .code(2);
}
