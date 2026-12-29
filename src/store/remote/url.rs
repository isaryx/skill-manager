use crate::error::SkmError;

/// Resolve a user ref to a git clone URL.
///
/// - `owner/repo` → `https://github.com/owner/repo.git`
/// - `https://`, `git@`, `ssh://`, `file://` → unchanged (after trim)
/// - Absolute local path → `file://` URL
pub fn resolve_url(ref_str: &str) -> Result<String, SkmError> {
    let trimmed = ref_str.trim();
    if trimmed.is_empty() {
        return Err(SkmError::Usage("repository ref cannot be empty".into()));
    }

    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(SkmError::Usage(
            "repository ref must not contain whitespace or control characters".into(),
        ));
    }

    if let Some(scheme_rest) = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .or_else(|| trimmed.strip_prefix("ssh://"))
    {
        validate_url_authority(scheme_rest, trimmed)?;
        return Ok(trimmed.to_string());
    }
    if let Some(rest) = trimmed.strip_prefix("git@") {
        let host = rest.split([':', '/']).next().unwrap_or("");
        if host.is_empty() || host.starts_with('-') {
            return Err(SkmError::Usage(format!(
                "invalid repository host in `{}`",
                redact_url_userinfo(trimmed)
            )));
        }
        return Ok(trimmed.to_string());
    }
    if trimmed.starts_with("file://") {
        return Ok(trimmed.to_string());
    }

    if trimmed.starts_with('/') {
        let canonical = std::path::Path::new(trimmed)
            .canonicalize()
            .map_err(|e| SkmError::Usage(format!("invalid path `{trimmed}`: {e}")))?;
        return Ok(format!("file://{}", canonical.display()));
    }

    if is_owner_repo(trimmed) {
        return Ok(format!("https://github.com/{trimmed}.git"));
    }

    Err(SkmError::Usage(format!(
        "invalid repository ref `{trimmed}`; use owner/repo (GitHub), a git URL, or an absolute path"
    )))
}

fn validate_url_authority(after_scheme: &str, full_url: &str) -> Result<(), SkmError> {
    let authority = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
    let host_port = authority
        .rsplit_once('@')
        .map(|(_, h)| h)
        .unwrap_or(authority);
    if host_port.is_empty() || host_port.starts_with('-') {
        return Err(SkmError::Usage(format!(
            "invalid repository URL `{}`",
            redact_url_userinfo(full_url)
        )));
    }
    Ok(())
}

/// Remove embedded `userinfo@` credentials from HTTP/HTTPS/SSH URLs for storage and display.
pub fn redact_url_userinfo(url: &str) -> String {
    for scheme in ["https://", "http://", "ssh://"] {
        if let Some(rest) = url.strip_prefix(scheme) {
            let split_at = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            let (authority, tail) = rest.split_at(split_at);
            if let Some((_, host_port)) = authority.rsplit_once('@') {
                return format!("{scheme}{host_port}{tail}");
            }
            return url.to_string();
        }
    }
    url.to_string()
}

/// Strip `github:` prefix from an import path (`github:owner/repo` → `owner/repo`).
pub fn github_import_ref(path: &std::path::Path) -> Option<String> {
    let s = path.to_string_lossy();
    s.strip_prefix("github:")
        .map(str::trim)
        .filter(|r| !r.is_empty())
        .map(ToString::to_string)
}

/// Store-relative checkout path for a resolved git URL.
///
/// GitHub repos use `remotes/<owner>/<repo>`. Other sources fall back to a stable path under
/// `remotes/_/…` so checkouts stay unique without colliding with library aliases.
pub fn checkout_relative_from_url(url: &str) -> Result<String, SkmError> {
    use crate::store::remote::paths::CHECKOUT_REL_PREFIX;

    if let Some(owner_repo) = github_owner_repo(url) {
        return Ok(format!("{CHECKOUT_REL_PREFIX}{owner_repo}"));
    }

    let normalized = normalize_url(url);
    if let Some(rest) = normalized.strip_prefix("file://") {
        let base = std::path::Path::new(rest)
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty() && *s != "." && *s != "..")
            .unwrap_or("checkout");
        let slug = short_url_hash(rest);
        let safe_base = sanitize_slug_segment(base);
        return Ok(format!("{CHECKOUT_REL_PREFIX}_local/{safe_base}-{slug}"));
    }

    let without_scheme = normalized
        .strip_prefix("https://")
        .or_else(|| normalized.strip_prefix("http://"))
        .or_else(|| normalized.strip_prefix("ssh://"))
        .or_else(|| normalized.strip_prefix("git@"))
        .unwrap_or(&normalized);
    let authority_end = without_scheme
        .find(['/', '?'])
        .unwrap_or(without_scheme.len());
    let (authority, path_tail) = without_scheme.split_at(authority_end);
    let clean_authority = authority
        .rsplit_once('@')
        .map(|(_, host)| host)
        .unwrap_or(authority);
    let clean = format!("{clean_authority}{path_tail}");
    let slug = sanitize_slug_segment(&clean.replace(['/', ':'], "-"));
    if slug.is_empty() {
        return Err(SkmError::Usage(
            "cannot derive checkout path from URL; pass a GitHub owner/repo ref".into(),
        ));
    }
    let hash = short_url_hash(&canonical_repo_key(url));
    Ok(format!("{CHECKOUT_REL_PREFIX}_/{slug}-{hash}"))
}

fn short_url_hash(input: &str) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(input.as_bytes());
    digest[..4].iter().map(|b| format!("{b:02x}")).collect()
}

fn sanitize_slug_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
            out.push(c);
        } else {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches(['-', '.']);
    if trimmed.is_empty() {
        "checkout".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Suggest a disambiguated library alias when the basename is taken.
pub fn suggest_alias(url: &str, basename: &str) -> String {
    if let Some(owner_repo) = github_owner_repo(url) {
        let owner = owner_repo.split('/').next().unwrap_or("remote");
        return format!("{owner}-{basename}");
    }
    format!("{basename}-2")
}

/// Derive the default library alias from a ref or URL.
pub fn name_from_url(ref_str: &str) -> Result<String, SkmError> {
    let trimmed = ref_str.trim();
    if is_owner_repo(trimmed) {
        return Ok(trimmed
            .rsplit('/')
            .next()
            .unwrap_or(trimmed)
            .to_ascii_lowercase());
    }

    let url = if trimmed.starts_with('/') {
        resolve_url(trimmed)?
    } else if trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed.starts_with("git@")
        || trimmed.starts_with("ssh://")
        || trimmed.starts_with("file://")
    {
        trimmed.to_string()
    } else {
        return Err(SkmError::Usage(format!(
            "cannot derive name from `{trimmed}`; pass --name"
        )));
    };

    let segment = url
        .split(['?', '#'])
        .next()
        .unwrap_or(&url)
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(&url);
    let name = strip_git_suffix(segment);
    if name.is_empty() {
        return Err(SkmError::Usage(
            "cannot derive repository name from URL; pass --name".into(),
        ));
    }
    Ok(name.to_ascii_lowercase())
}

fn strip_git_suffix(s: &str) -> &str {
    if s.len() >= 4 && s[s.len() - 4..].eq_ignore_ascii_case(".git") {
        &s[..s.len() - 4]
    } else {
        s
    }
}

/// Normalize a URL for duplicate detection (lowercase scheme/host/path, strip `.git` suffix;
/// preserves case for `file://` paths).
pub fn normalize_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/');
    let without_git = strip_git_suffix(trimmed);

    if let Some((scheme, rest)) = without_git.split_once("://") {
        let scheme_lower = scheme.to_ascii_lowercase();
        if scheme_lower == "file" {
            return format!("file://{rest}");
        }
        if matches!(scheme_lower.as_str(), "https" | "http" | "ssh") {
            return format!("{scheme_lower}://{}", rest.to_lowercase());
        }
    }

    if let Some(rest) = without_git.strip_prefix("git@") {
        return format!("git@{}", rest.to_lowercase());
    }

    without_git.to_lowercase()
}

/// Canonical duplicate-detection key (treats GitHub HTTPS and SSH URLs as the same repo).
pub fn canonical_repo_key(url: &str) -> String {
    if let Some(owner_repo) = github_owner_repo(url) {
        return format!("github:{owner_repo}");
    }
    normalize_url(url)
}

/// Extract `owner/repo` from a GitHub HTTPS, `ssh://`, or `git@` URL, if present.
pub fn github_owner_repo(url: &str) -> Option<String> {
    let normalized = normalize_url(url);
    let rest = if let Some(after) = normalized.strip_prefix("https://") {
        let (authority, path) = after.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        if host != "github.com" {
            return None;
        }
        path
    } else if let Some(after) = normalized.strip_prefix("ssh://") {
        let (authority, path) = after.split_once('/')?;
        let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
        if host != "github.com" {
            return None;
        }
        path
    } else {
        normalized.strip_prefix("git@github.com:")?
    };
    let parts: Vec<&str> = rest.split('/').collect();
    if parts.len() == 2 && is_valid_github_segment(parts[0]) && is_valid_github_segment(parts[1]) {
        return Some(format!(
            "{}/{}",
            parts[0].to_ascii_lowercase(),
            parts[1].to_ascii_lowercase()
        ));
    }
    None
}

fn is_valid_github_segment(seg: &str) -> bool {
    !seg.is_empty()
        && seg != "."
        && seg != ".."
        && !seg.starts_with('-')
        && seg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn is_owner_repo(s: &str) -> bool {
    if s.contains("://") || s.starts_with('/') || s.contains('\\') {
        return false;
    }
    let parts: Vec<&str> = s.split('/').collect();
    parts.len() == 2
        && is_valid_github_segment(parts[0])
        && is_valid_github_segment(parts[1])
        && !parts[0].contains('.')
}

/// Whether `owner/repo` is valid GitHub shorthand (used by browse and URL resolution).
pub(crate) fn is_github_owner_repo(owner: &str, repo: &str) -> bool {
    is_valid_github_segment(owner) && is_valid_github_segment(repo) && !owner.contains('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_owner_repo_from_https_and_ssh() {
        assert_eq!(
            github_owner_repo("https://github.com/jverhoeks/myskills.git").as_deref(),
            Some("jverhoeks/myskills")
        );
        assert_eq!(
            github_owner_repo("git@github.com:O/R.git").as_deref(),
            Some("o/r")
        );
        assert!(github_owner_repo("https://gitlab.com/g/r.git").is_none());
    }

    #[test]
    fn owner_repo_resolves_to_github_https() {
        assert_eq!(
            resolve_url("jverhoeks/myskills").unwrap(),
            "https://github.com/jverhoeks/myskills.git"
        );
    }

    #[test]
    fn https_url_passes_through() {
        let url = "https://github.com/o/r.git";
        assert_eq!(resolve_url(url).unwrap(), url);
    }

    #[test]
    fn ssh_url_passes_through() {
        let url = "git@github.com:o/r.git";
        assert_eq!(resolve_url(url).unwrap(), url);
    }

    #[test]
    fn checkout_relative_from_github_url() {
        assert_eq!(
            checkout_relative_from_url(
                "https://github.com/jakubkrehel/make-interfaces-feel-better.git"
            )
            .unwrap(),
            "remotes/jakubkrehel/make-interfaces-feel-better"
        );
    }

    #[test]
    fn suggest_alias_prefixes_owner() {
        assert_eq!(
            suggest_alias(
                "https://github.com/jakubkrehel/make-interfaces-feel-better.git",
                "make-interfaces-feel-better"
            ),
            "jakubkrehel-make-interfaces-feel-better"
        );
    }

    #[test]
    fn name_from_owner_repo() {
        assert_eq!(name_from_url("jverhoeks/myskills").unwrap(), "myskills");
    }

    #[test]
    fn name_from_https_url() {
        assert_eq!(
            name_from_url("https://github.com/o/my-repo.git").unwrap(),
            "my-repo"
        );
    }

    #[test]
    fn github_import_ref_strips_prefix() {
        assert_eq!(
            github_import_ref(std::path::Path::new("github:owner/repo")).as_deref(),
            Some("owner/repo")
        );
        assert!(github_import_ref(std::path::Path::new("./local")).is_none());
    }

    #[test]
    fn normalize_strips_git_and_lowercases_host() {
        assert_eq!(
            normalize_url("https://GitHub.com/O/R.git"),
            "https://github.com/o/r"
        );
        assert_eq!(
            normalize_url("git@github.com:O/R.git"),
            "git@github.com:o/r"
        );
    }

    #[test]
    fn gitlab_https_url_passes_through() {
        let url = "https://gitlab.com/group/my-repo.git";
        assert_eq!(resolve_url(url).unwrap(), url);
    }

    #[test]
    fn github_owner_repo_rejects_traversal_and_invalid_segments() {
        assert!(github_owner_repo("https://github.com/../profiles").is_none());
        assert!(github_owner_repo("https://github.com/owner/..").is_none());
        assert!(github_owner_repo("https://github.com/-bad/repo").is_none());
        assert!(github_owner_repo("https://github.com/owner/repo?x=1").is_none());
    }

    #[test]
    fn name_from_url_lowercases_and_strips_uppercase_git_suffix() {
        assert_eq!(name_from_url("Owner/MyRepo").unwrap(), "myrepo");
        assert_eq!(
            name_from_url("https://github.com/O/MyRepo.GIT").unwrap(),
            "myrepo"
        );
    }

    #[test]
    fn file_urls_with_same_basename_do_not_collide() {
        let a = checkout_relative_from_url("file:///tmp/skills").unwrap();
        let b = checkout_relative_from_url("file:///var/skills").unwrap();
        assert_ne!(a, b);
        assert!(a.starts_with("remotes/_local/skills-"));
    }

    #[test]
    fn checkout_slug_strips_userinfo_credentials() {
        let rel = checkout_relative_from_url("https://user:secret-token@gitlab.com/group/repo.git")
            .unwrap();
        assert!(!rel.contains("secret-token"));
        assert!(!rel.contains("user"));
    }

    #[test]
    fn canonical_repo_key_matches_github_https_and_ssh() {
        assert_eq!(
            canonical_repo_key("https://github.com/Owner/Repo.GIT"),
            canonical_repo_key("git@github.com:owner/repo.git")
        );
    }

    #[test]
    fn non_github_urls_do_not_collide_on_checkout_slug() {
        let a = checkout_relative_from_url("https://gitlab.example/a/b.git").unwrap();
        let b = checkout_relative_from_url("https://gitlab.example/a-b.git").unwrap();
        let c = checkout_relative_from_url("ssh://gitlab.example/a/b.git").unwrap();
        assert_ne!(a, b);
        assert_ne!(a, c);
        assert_ne!(b, c);
    }

    #[test]
    fn redact_url_userinfo_strips_credentials() {
        assert_eq!(
            redact_url_userinfo("https://user:secret@gitlab.com/group/repo.git"),
            "https://gitlab.com/group/repo.git"
        );
        assert_eq!(
            redact_url_userinfo("https://gitlab.com/group/x@y/repo.git"),
            "https://gitlab.com/group/x@y/repo.git"
        );
    }

    #[test]
    fn github_owner_repo_rejects_extra_path_segments() {
        assert!(github_owner_repo("https://github.com/owner/repo/tree/main").is_none());
    }

    #[test]
    fn resolve_url_rejects_whitespace_control_and_dash_host() {
        assert!(resolve_url("https://-bad/repo.git").is_err());
        assert!(resolve_url("ssh://-oProxyCommand=x/repo").is_err());
        assert!(resolve_url("https://example.com/a\nb.git").is_err());
        assert!(resolve_url("git@-bad:owner/repo.git").is_err());
    }
}
