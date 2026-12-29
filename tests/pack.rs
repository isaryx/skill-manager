mod common;

use std::fs;

use predicates::prelude::*;
use tempfile::TempDir;

use common::{init_project, with_env, write_profile, write_skill};

fn write_skill_tree(dir: &std::path::Path, name: &str) {
    let root = dir.join(name);
    fs::create_dir_all(root.join("child")).unwrap();
    fs::write(root.join("SKILL.md"), "# parent").unwrap();
    fs::write(root.join("child/SKILL.md"), "# child").unwrap();
}

#[test]
fn tree_import_creates_local_pack_registry() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill_tree(src.path(), "engineering");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("engineering").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("engineering"))
        .stdout(predicate::str::contains("engineering/child"));

    assert!(store.path().join(".skm/packs/engineering.toml").is_file());
    assert!(store.path().join("engineering/child/SKILL.md").is_file());
}

#[test]
fn tree_import_rejects_as_flag() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill_tree(src.path(), "engineering");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("engineering").to_str().unwrap(),
            "--copy",
            "--as",
            "alias",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--pack"));
}

#[test]
fn pack_ls_json_lists_local_pack() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill_tree(src.path(), "engineering");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("engineering").to_str().unwrap(),
            "--copy",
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
    assert_eq!(pack["name"], "engineering");
    assert_eq!(pack["kind"], "local");
    assert_eq!(pack["skill_count"], 2);
}

#[test]
fn pack_rename_updates_local_library_and_profiles() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill_tree(src.path(), "engineering");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("engineering").to_str().unwrap(),
            "--copy",
        ])
        .assert()
        .success();

    write_profile(store.path(), "work", &["engineering/child"]);
    with_env(home.path(), store.path())
        .args(["pack", "rename", "engineering", "eng"])
        .assert()
        .success();

    assert!(store.path().join("eng/child/SKILL.md").is_file());
    assert!(!store.path().join("engineering").exists());
    assert!(store.path().join(".skm/packs/eng.toml").is_file());

    with_env(home.path(), store.path())
        .args(["profile", "show", "work"])
        .assert()
        .success()
        .stdout(predicate::str::contains("eng/child"));
}

#[test]
fn pack_pull_rejects_local_pack_name() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
            "--copy",
            "--pack",
            "tools",
        ])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["pack", "pull", "tools"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("local pack"));
}

#[test]
fn pack_pin_rejects_local_pack() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
            "--copy",
            "--pack",
            "tools",
        ])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["pack", "pin", "tools", "main"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("local pack"));
}

#[test]
fn pack_rm_force_removes_local_pack_and_profile_refs() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(src.path(), "solo");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
            "--copy",
            "--pack",
            "tools",
        ])
        .assert()
        .success();

    write_profile(store.path(), "work", &["tools/solo"]);
    with_env(home.path(), store.path())
        .args(["pack", "rm", "tools", "--force"])
        .assert()
        .success();

    assert!(!store.path().join("tools").exists());
    assert!(!store.path().join(".skm/packs/tools.toml").exists());

    let profile = fs::read_to_string(store.path().join(".skm/profiles/work.toml")).unwrap();
    assert!(!profile.contains("tools/solo"));
}

#[test]
fn pack_rm_dry_run_leaves_pack_intact() {
    let home = TempDir::new().unwrap();
    let store = TempDir::new().unwrap();
    let src = TempDir::new().unwrap();
    write_skill(&src.path().join("solo"), "solo");

    init_project(home.path(), store.path());
    with_env(home.path(), store.path())
        .args([
            "pack",
            "import",
            src.path().join("solo").to_str().unwrap(),
            "--copy",
            "--pack",
            "tools",
        ])
        .assert()
        .success();

    with_env(home.path(), store.path())
        .args(["pack", "rm", "tools", "--dry-run"])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "(dry-run) would remove local pack `tools`",
        ));

    assert!(store.path().join("tools").exists());
    assert!(store.path().join(".skm/packs/tools.toml").exists());
}
