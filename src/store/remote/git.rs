use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use crate::error::SkmError;
use crate::store::remote::url::redact_url_userinfo;

/// Reject git refs/pins that could be parsed as CLI flags, rev expressions, or contain
/// whitespace/control characters anywhere in the string.
pub fn validate_git_ref(git_ref: &str) -> Result<(), SkmError> {
    let invalid = || {
        SkmError::Usage(format!(
            "invalid git ref `{}`",
            crate::progress::sanitize_text(git_ref)
        ))
    };
    if git_ref.is_empty()
        || git_ref.starts_with('-')
        || git_ref.starts_with('/')
        || git_ref.ends_with('/')
        || git_ref.ends_with('.')
        || git_ref.contains("..")
        || git_ref.contains("//")
        || git_ref.contains("@{")
        || git_ref.ends_with(".lock")
        || git_ref.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '^' | '~' | ':' | '?' | '*' | '[' | '\\')
        })
    {
        return Err(invalid());
    }
    if git_ref
        .split('/')
        .any(|seg| seg.is_empty() || seg.starts_with('.') || seg.ends_with(".lock"))
    {
        return Err(invalid());
    }
    Ok(())
}

pub fn git_available() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

pub fn require_git() -> Result<(), SkmError> {
    if git_available() {
        Ok(())
    } else {
        Err(SkmError::GitNotFound)
    }
}

pub fn clone_repo(url: &str, dest: &Path, pin: Option<&str>) -> Result<(), SkmError> {
    require_git()?;
    if dest.symlink_metadata().is_ok() {
        return Err(SkmError::Usage(format!(
            "checkout path already exists: {}",
            dest.display()
        )));
    }

    let mut args: Vec<&OsStr> = vec![OsStr::new("clone"), OsStr::new("--quiet")];
    if let Some(pin) = pin {
        validate_git_ref(pin)?;
        args.push(OsStr::new("--branch"));
        args.push(OsStr::new(pin));
    }
    args.push(OsStr::new("--"));
    args.push(OsStr::new(url));
    args.push(dest.as_os_str());

    run_git_os(&args, None).map_err(|err| clarify_clone_error(url, err))
}

/// Fast-forward the checkout to the latest upstream for its pin (or default branch).
pub fn update_checkout(checkout: &Path, pin: Option<&str>) -> Result<String, SkmError> {
    require_git()?;
    match pin {
        None => run_git(&["pull", "--ff-only", "--quiet"], Some(checkout))?,
        Some(pin) => {
            validate_git_ref(pin)?;
            run_git(&["fetch", "--quiet", "origin"], Some(checkout))?;
            run_git(&["checkout", "--quiet", pin, "--"], Some(checkout))?;
            if !looks_like_commit(pin) && !is_tag_ref(checkout, pin) {
                run_git(
                    &["pull", "--ff-only", "--quiet", "origin", "--", pin],
                    Some(checkout),
                )?;
            }
        }
    }
    current_commit(checkout)
}

pub fn checkout_default_branch(checkout: &Path) -> Result<(), SkmError> {
    require_git()?;
    run_git(&["fetch", "--quiet", "origin"], Some(checkout))?;

    if let Ok(sym) = git_output(
        &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        Some(checkout),
    ) {
        let branch = sym.trim().strip_prefix("origin/").unwrap_or(sym.trim());
        validate_git_ref(branch)?;
        run_git(&["checkout", "--quiet", branch, "--"], Some(checkout))?;
        run_git(
            &["pull", "--ff-only", "--quiet", "origin", "--", branch],
            Some(checkout),
        )?;
        return Ok(());
    }

    for candidate in ["main", "master"] {
        if run_git(&["checkout", "--quiet", candidate, "--"], Some(checkout)).is_ok() {
            run_git(
                &["pull", "--ff-only", "--quiet", "origin", "--", candidate],
                Some(checkout),
            )?;
            return Ok(());
        }
    }

    Err(SkmError::Usage(
        "cannot determine default branch for remote checkout".into(),
    ))
}

pub fn checkout_ref(checkout: &Path, pin: &str) -> Result<(), SkmError> {
    require_git()?;
    validate_git_ref(pin)?;
    run_git(&["fetch", "--quiet", "origin"], Some(checkout))?;
    run_git(&["checkout", "--quiet", pin, "--"], Some(checkout))
}

pub fn current_commit(checkout: &Path) -> Result<String, SkmError> {
    require_git()?;
    let output = git_output(&["rev-parse", "HEAD"], Some(checkout))?;
    Ok(output.trim().to_string())
}

/// Last commit that touched `path` within `checkout`, or `HEAD` when the path has no history.
pub fn path_last_commit(checkout: &Path, path: &Path) -> Result<String, SkmError> {
    require_git()?;
    let rel = path
        .strip_prefix(checkout)
        .map_err(|e| SkmError::Io(std::io::Error::other(e.to_string())))?;
    let rel_arg = if rel.as_os_str().is_empty() {
        ".".to_string()
    } else {
        rel.to_string_lossy().into_owned()
    };
    let output = git_output(
        &["log", "-1", "--format=%H", "--", &rel_arg],
        Some(checkout),
    )?;
    let trimmed = output.trim();
    if trimmed.is_empty() {
        current_commit(checkout)
    } else {
        Ok(trimmed.to_string())
    }
}

fn is_tag_ref(checkout: &Path, pin: &str) -> bool {
    let tag_ref = format!("refs/tags/{pin}");
    git_command()
        .args(["show-ref", "--verify", "--quiet", &tag_ref])
        .current_dir(checkout)
        .output()
        .is_ok_and(|o| o.status.success())
}

fn looks_like_commit(pin: &str) -> bool {
    (7..=40).contains(&pin.len()) && pin.chars().all(|c| c.is_ascii_hexdigit())
}

fn clarify_clone_error(url: &str, err: SkmError) -> SkmError {
    let safe_url = redact_url_userinfo(url);
    match err {
        SkmError::GitCommandFailed { command, stderr } => {
            let lower = stderr.to_lowercase();
            let hint = if lower.contains("repository not found") {
                format!("repository not found or not accessible: {safe_url}")
            } else if lower.contains("could not read username")
                || lower.contains("authentication failed")
            {
                format!(
                    "cannot access repository (not found, private, or auth required): {safe_url}"
                )
            } else {
                stderr.replace(url, &safe_url)
            };
            SkmError::GitCommandFailed {
                command,
                stderr: hint,
            }
        }
        other => other,
    }
}

fn git_command() -> Command {
    let mut cmd = Command::new("git");
    cmd.args(["-c", "protocol.ext.allow=never"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_ALLOW_PROTOCOL", "https:http:ssh:git:file");
    cmd
}

fn format_git_command(args: &[&OsStr]) -> String {
    let joined: Vec<String> = args
        .iter()
        .map(|a| redact_url_userinfo(&a.to_string_lossy()))
        .collect();
    format!("git {}", joined.join(" "))
}

fn run_git(args: &[&str], cwd: Option<&Path>) -> Result<(), SkmError> {
    let os_args: Vec<&OsStr> = args.iter().map(|s| OsStr::new(*s)).collect();
    run_git_os(&os_args, cwd)
}

fn run_git_os(args: &[&OsStr], cwd: Option<&Path>) -> Result<(), SkmError> {
    let output = git_command()
        .args(args)
        .current_dir(cwd.unwrap_or(Path::new(".")))
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(SkmError::GitCommandFailed {
            command: format_git_command(args),
            stderr,
        })
    }
}

fn git_output(args: &[&str], cwd: Option<&Path>) -> Result<String, SkmError> {
    let output = git_command()
        .args(args)
        .current_dir(cwd.unwrap_or(Path::new(".")))
        .output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let os_args: Vec<&OsStr> = args.iter().map(|s| OsStr::new(*s)).collect();
        Err(SkmError::GitCommandFailed {
            command: format_git_command(&os_args),
            stderr,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::process::Command;
    use tempfile::TempDir;

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    }

    fn git(dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(dir)
            .env("PRE_COMMIT_ALLOW_NO_CONFIG", "1")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "core.hooksPath=/dev/null",
            ])
            .args(args)
            .status()
            .expect("git spawn");
        assert!(status.success(), "git {args:?} failed in {}", dir.display());
    }

    fn default_branch(repo: &Path) -> String {
        git_output(&["rev-parse", "--abbrev-ref", "HEAD"], Some(repo))
            .unwrap()
            .trim()
            .to_string()
    }

    #[test]
    fn validate_git_ref_rejects_option_injection_and_traversal() {
        assert!(validate_git_ref("main").is_ok());
        assert!(validate_git_ref("v1.0.0").is_ok());
        assert!(validate_git_ref("release/1.2").is_ok());
        assert!(validate_git_ref("--upload-pack=/bin/sh").is_err());
        assert!(validate_git_ref("-B").is_err());
        assert!(validate_git_ref("a..b").is_err());
        assert!(validate_git_ref("").is_err());
        assert!(validate_git_ref("bad ref").is_err());
        assert!(validate_git_ref("main\n").is_err());
        assert!(validate_git_ref(" main").is_err());
        assert!(validate_git_ref("HEAD@{0}").is_err());
        assert!(validate_git_ref("HEAD~1").is_err());
        assert!(validate_git_ref("refs/heads/foo.lock").is_err());
        assert!(validate_git_ref("a//b").is_err());
    }

    #[test]
    fn commit_pin_detection() {
        assert!(looks_like_commit("abc1234"));
        assert!(looks_like_commit(
            "f3bbc1d3b82cdf56d0e793271c0a7ea064598b15"
        ));
        assert!(!looks_like_commit("main"));
        assert!(!looks_like_commit("v1.0.0"));
    }

    #[test]
    fn update_checkout_branch_pin_fails_when_fast_forward_blocked() {
        if !git_available() {
            return;
        }

        let origin = TempDir::new().unwrap();
        fs::create_dir_all(origin.path().join("skills/a")).unwrap();
        fs::write(origin.path().join("skills/a/SKILL.md"), "# a\n").unwrap();
        git(origin.path(), &["init", "--quiet", "--template="]);
        git(origin.path(), &["config", "user.email", "test@example.com"]);
        git(origin.path(), &["config", "user.name", "test"]);
        git(origin.path(), &["add", "."]);
        git(origin.path(), &["commit", "-m", "init", "--quiet"]);
        let branch = default_branch(origin.path());

        let bare = TempDir::new().unwrap();
        git(bare.path(), &["init", "--bare", "--quiet", "--template="]);
        let bare_url = format!("file://{}", bare.path().display());
        git(origin.path(), &["remote", "add", "origin", &bare_url]);
        git(origin.path(), &["push", "-u", "origin", &branch, "--quiet"]);

        let checkout_parent = TempDir::new().unwrap();
        let checkout = checkout_parent.path().join("checkout");
        clone_repo(&bare_url, &checkout, Some(&branch)).unwrap();

        fs::write(checkout.join("skills/a/SKILL.md"), "# local diverge\n").unwrap();
        git(&checkout, &["config", "user.email", "test@example.com"]);
        git(&checkout, &["config", "user.name", "test"]);
        git(&checkout, &["add", "."]);
        git(&checkout, &["commit", "-m", "local diverge", "--quiet"]);

        fs::write(
            origin.path().join("skills/a/SKILL.md"),
            "# upstream advance\n",
        )
        .unwrap();
        git(origin.path(), &["add", "."]);
        git(
            origin.path(),
            &["commit", "-m", "upstream advance", "--quiet"],
        );
        git(origin.path(), &["push", "origin", &branch, "--quiet"]);

        let err = update_checkout(&checkout, Some(&branch)).unwrap_err();
        assert!(
            matches!(err, SkmError::GitCommandFailed { .. }),
            "expected ff-only pull to fail after divergence, got {err:?}"
        );
    }
}
