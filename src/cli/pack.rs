use std::env;
use std::path::Path;

use crate::cli::output::write_json;
use crate::config::PackRegistration;
use crate::error::SkmError;
use crate::progress;
use crate::setup::clear_active_profile_if_empty;
use crate::store::packs::{
    list_packs, read_pack, registry::collect_pack_skill_ids, remove_pack, rename_pack,
};
use crate::store::remote::skills_sh::{
    fetch_leaderboard, format_installs, registered_github_owner_repos,
};
use crate::store::remote::{
    clear_repo_pin, list_repos, pull_remotes, register_repo, set_repo_pin, show_repo_pin,
    PullOptions,
};
use crate::store::StorePaths;
use crate::tui::{MultiSelect, MultiSelectItem};
use crate::util::validate_store_entry_name;
use std::io::{self, IsTerminal};

pub fn run_pack_add(
    store: &StorePaths,
    ref_str: &str,
    pack: Option<&str>,
    strict: bool,
    pin: Option<&str>,
) -> Result<(), SkmError> {
    let ref_str = crate::store::remote::url::github_import_ref(Path::new(ref_str))
        .unwrap_or_else(|| ref_str.to_string());
    if let Some(name) = pack {
        validate_store_entry_name(name)?;
    }
    progress::step(format!(
        "registering remote pack `{}`",
        crate::store::remote::url::redact_url_userinfo(&ref_str)
    ));
    register_repo(store, &ref_str, pack, strict, pin)?;
    Ok(())
}

pub fn run_pack_pull(
    store: &StorePaths,
    name: Option<&str>,
    dry_run: bool,
) -> Result<(), SkmError> {
    if let Some(name) = name {
        ensure_remote_pack(store, name, "pull")?;
    }

    if dry_run {
        progress::step("(dry-run) pulling remote packs");
    } else {
        progress::step("pulling remote packs");
    }

    pull_remotes(
        store,
        PullOptions {
            dry_run,
            repo_filter: name.map(str::to_string),
        },
    )
    .map_err(|e| e.op("pulling remote packs"))
}

pub fn run_pack_pin(
    store: &StorePaths,
    name: &str,
    pin: Option<&str>,
    clear: bool,
) -> Result<(), SkmError> {
    ensure_remote_pack(store, name, "pin")?;
    validate_store_entry_name(name)?;
    if clear {
        if pin.is_some() {
            return Err(SkmError::Usage(
                "pass either a ref or --clear, not both".into(),
            ));
        }
        clear_repo_pin(store, name)?;
        progress::step(format!(
            "cleared pin for remote `{name}` (tracks default branch)"
        ));
        return Ok(());
    }
    match pin {
        Some(pin) => {
            set_repo_pin(store, name, pin)?;
            progress::step(format!("pinned remote `{name}` to `{pin}`"));
        }
        None => show_repo_pin(store, name)?,
    }
    Ok(())
}

pub fn run_pack_browse(store: &StorePaths, strict: bool) -> Result<(), SkmError> {
    if !io::stdin().is_terminal() || !io::stderr().is_terminal() {
        return Err(SkmError::NotATty);
    }
    store.ensure_initialized()?;

    progress::step("fetching skills.sh leaderboard");
    let leaderboard = fetch_leaderboard()?;

    let registered = registered_github_owner_repos(&list_repos(store)?);
    let items = leaderboard.iter().map(|entry| {
        let key = entry.owner_repo();
        let hint = format!(
            "{} skill{} · {} installs",
            entry.skill_count,
            if entry.skill_count == 1 { "" } else { "s" },
            format_installs(entry.installs)
        );
        if registered.contains(&key) {
            MultiSelectItem::new(key)
                .note(format!("{hint}, registered"))
                .selectable(false)
        } else {
            MultiSelectItem::new(key).hint(hint)
        }
    });

    let selected = MultiSelect::new("skills.sh leaderboard — select repositories to add")
        .items(items)
        .interact()?;

    for ref_str in selected {
        run_pack_add(store, &ref_str, None, strict, None)?;
    }
    Ok(())
}

pub fn run_pack_ls(store: &StorePaths, json: bool) -> Result<(), SkmError> {
    store.ensure_initialized()?;
    let packs = list_packs(store)?;
    if json {
        let mut payload = Vec::with_capacity(packs.len());
        for pack in &packs {
            let skill_count = collect_pack_skill_ids(store, pack)?.len();
            payload.push(PackJson {
                name: pack.name.clone(),
                kind: pack.kind.as_str(),
                url: pack
                    .url
                    .as_deref()
                    .map(crate::store::remote::url::redact_url_userinfo),
                source_path: pack.source_path.clone(),
                commit: pack.commit.clone(),
                skills_root: pack.skills_root.clone(),
                skill_count,
                updated_at: pack.updated_at.clone(),
                pin: pack.pin.clone(),
            });
        }
        let body = serde_json::json!({ "packs": payload });
        write_json(&body)?;
        return Ok(());
    }

    if packs.is_empty() {
        return Ok(());
    }

    for pack in packs {
        let count = collect_pack_skill_ids(store, &pack)?.len();
        let kind = pack.kind.as_str();
        let source = pack_source(&pack);
        let pin = pack
            .pin
            .as_deref()
            .map(|p| format!(" pin={p}"))
            .unwrap_or_default();
        let commit = pack
            .commit
            .as_deref()
            .map(|c| format!(" {}", c.chars().take(7).collect::<String>()))
            .unwrap_or_default();
        println!(
            "{kind} {name}  {source}{commit}  {count} skill{}{pin}",
            if count == 1 { "" } else { "s" },
            name = pack.name
        );
    }
    Ok(())
}

pub fn run_pack_show(store: &StorePaths, name: &str) -> Result<(), SkmError> {
    validate_store_entry_name(name)?;
    let pack = read_pack(store, name)?;
    let skills = collect_pack_skill_ids(store, &pack)?;
    println!("{} pack `{name}`", pack.kind.as_str());
    if let Some(url) = &pack.url {
        println!(
            "url: {}",
            crate::progress::sanitize_text(&crate::store::remote::url::redact_url_userinfo(url))
        );
    }
    if let Some(path) = &pack.source_path {
        println!("source: {}", crate::progress::sanitize_text(path));
    }
    if let Some(checkout) = &pack.checkout {
        println!("checkout: {}", crate::progress::sanitize_text(checkout));
    }
    if let Some(commit) = &pack.commit {
        println!("commit: {}", crate::progress::sanitize_text(commit));
    }
    if let Some(pin) = &pack.pin {
        println!("pin: {}", crate::progress::sanitize_text(pin));
    }
    if let Some(root) = &pack.skills_root {
        println!(
            "skills_root: {}",
            if root.is_empty() { "." } else { root.as_str() }
        );
    }
    if let Some(err) = &pack.last_pull_error {
        println!("last_pull_error: {}", crate::progress::sanitize_text(err));
    }
    println!(
        "updated_at: {}",
        crate::progress::sanitize_text(&pack.updated_at)
    );
    if skills.is_empty() {
        println!("skills: (none)");
    } else {
        println!("skills:");
        for id in skills {
            println!("  {id}");
        }
    }
    Ok(())
}

pub fn run_pack_rename(store: &StorePaths, old_name: &str, new_name: &str) -> Result<(), SkmError> {
    validate_store_entry_name(old_name)?;
    validate_store_entry_name(new_name)?;
    rename_pack(store, old_name, new_name)?;
    Ok(())
}

pub fn run_pack_rm(store: &StorePaths, name: &str, force: bool) -> Result<(), SkmError> {
    validate_store_entry_name(name)?;
    let updated_profiles = remove_pack(store, name, force)?;
    let cwd = env::current_dir()?;
    for profile_name in &updated_profiles {
        clear_active_profile_if_empty(&cwd, store, profile_name)?;
    }
    Ok(())
}

fn ensure_remote_pack(store: &StorePaths, name: &str, verb: &str) -> Result<(), SkmError> {
    validate_store_entry_name(name)?;
    let pack = read_pack(store, name)?;
    if pack.is_remote() {
        return Ok(());
    }
    Err(SkmError::Usage(format!(
        "`{name}` is a local pack; {verb} applies to remote packs only"
    )))
}

fn pack_source(pack: &PackRegistration) -> String {
    match pack.url.as_deref() {
        Some(url) => crate::store::remote::url::redact_url_userinfo(url),
        None => pack.source_path.as_deref().unwrap_or("-").to_string(),
    }
}

#[derive(serde::Serialize)]
struct PackJson {
    name: String,
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skills_root: Option<String>,
    skill_count: usize,
    updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pin: Option<String>,
}
