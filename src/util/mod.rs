use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::error::SkmError;

pub mod skill_id;
pub mod skill_spec;

/// Validate a single path segment: `[a-z0-9][a-z0-9._-]*`
pub fn validate_skill_id(id: &str) -> Result<(), SkmError> {
    validate_name(id, |name| SkmError::InvalidSkillId(name.to_string()))
}

/// Validate a store skill id (single segment or nested path like `engineering/tdd`).
pub fn validate_store_skill_id(id: &str) -> Result<(), SkmError> {
    if id.is_empty() || id.contains("..") || id.starts_with('/') || id.ends_with('/') {
        return Err(SkmError::InvalidSkillId(id.to_string()));
    }
    for segment in id.split('/') {
        validate_skill_id(segment)?;
    }
    Ok(())
}

/// Validate a single-segment store entry name (bundle root or top-level skill).
pub fn validate_store_entry_name(name: &str) -> Result<(), SkmError> {
    validate_skill_id(name)
}

/// Profile names use the same rules as single-segment skill IDs.
pub fn validate_profile_name(name: &str) -> Result<(), SkmError> {
    validate_name(name, |n| SkmError::InvalidProfileName(n.to_string()))
}

fn validate_name(name: &str, invalid: impl FnOnce(&str) -> SkmError) -> Result<(), SkmError> {
    if name.is_empty() {
        return Err(invalid(name));
    }
    if name == ".skm" || name.starts_with('.') {
        return Err(SkmError::ReservedName(name.to_string()));
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err(invalid(name));
    }
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return Err(invalid(name));
    };
    if !first.is_ascii_lowercase() && !first.is_ascii_digit() {
        return Err(invalid(name));
    }
    for c in chars {
        if !c.is_ascii_lowercase() && !c.is_ascii_digit() && c != '.' && c != '_' && c != '-' {
            return Err(invalid(name));
        }
    }
    Ok(())
}

/// Canonicalize `path` when possible; for nonexistent paths, canonicalize the nearest
/// existing ancestor and rejoin trailing `Normal` components. Returns `None` on errors
/// such as symlink loops, dangling symlinks, or trailing `..` components.
fn resolve_for_containment(path: &Path) -> Option<PathBuf> {
    match path.canonicalize() {
        Ok(canon) => return Some(canon),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(_) => return None,
    }
    if fs::symlink_metadata(path)
        .map(|m| m.file_type().is_symlink())
        .unwrap_or(false)
    {
        return None;
    }
    let mut missing = Vec::new();
    let mut cur = path;
    loop {
        let name = cur.file_name()?;
        missing.push(name.to_os_string());
        cur = cur.parent()?;
        if cur.as_os_str().is_empty() {
            cur = Path::new(".");
        }
        match cur.canonicalize() {
            Ok(mut base) => {
                for seg in missing.into_iter().rev() {
                    let s = Path::new(&seg);
                    if !matches!(s.components().next(), Some(Component::Normal(_))) {
                        return None;
                    }
                    base.push(seg);
                }
                return Some(base);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if fs::symlink_metadata(cur)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false)
                {
                    return None;
                }
            }
            Err(_) => return None,
        }
    }
}

/// True when `child` is `base` or a path under `base` (not a string-prefix sibling).
pub fn is_path_inside(base: &Path, child: &Path) -> bool {
    let (Some(base), Some(child)) = (
        resolve_for_containment(base),
        resolve_for_containment(child),
    ) else {
        return false;
    };
    if child == base {
        return true;
    }
    child
        .strip_prefix(&base)
        .is_ok_and(|rel| matches!(rel.components().next(), Some(Component::Normal(_))))
}

/// Content hash of a directory tree (sorted paths, skipping `.git/`, length-delimited sha256).
pub fn hash_directory(path: &Path) -> Result<String, SkmError> {
    let mut hasher = Sha256::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for entry in WalkDir::new(path)
        .into_iter()
        .filter_entry(|e| e.depth() == 0 || e.file_name() != ".git")
    {
        let entry = entry.map_err(|e| SkmError::Io(std::io::Error::other(e.to_string())))?;
        if entry.file_type().is_file() {
            files.push(entry.into_path());
        }
    }
    files.sort();

    let mut buf = [0u8; 65536];
    for file in files {
        let rel = file
            .strip_prefix(path)
            .map_err(|e| SkmError::Io(std::io::Error::other(e.to_string())))?;
        let rel_bytes = rel.as_os_str().as_encoded_bytes();
        hasher.update((rel_bytes.len() as u64).to_le_bytes());
        hasher.update(rel_bytes);
        let mut f = fs::File::open(&file)?;
        let file_len = f.metadata()?.len();
        hasher.update(file_len.to_le_bytes());
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hasher.update(&buf[..n]);
        }
    }

    let digest = hasher.finalize();
    let hex = digest
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Ok(format!("sha256:{hex}"))
}

/// Recursively copy a directory. Rejects symlinks in the source tree.
pub fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), SkmError> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let meta = fs::symlink_metadata(&src_path)?;
        if meta.file_type().is_symlink() {
            return Err(SkmError::SymlinkInSkillTree(src_path));
        }
        let dst_path = dst.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_all(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

static TEMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `content` atomically by creating a unique temp file in the same directory,
/// syncing it to disk, preserving existing permissions, and renaming into place.
pub fn atomic_write(path: &Path, content: impl AsRef<[u8]>) -> Result<(), SkmError> {
    let content = content.as_ref();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let file_name = path
        .file_name()
        .ok_or_else(|| SkmError::Io(std::io::Error::other("path has no file name")))?;
    let existing_perms = fs::metadata(path).ok().map(|m| m.permissions());

    let (tmp, mut file) = loop {
        let seq = TEMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = path.with_file_name(format!(
            ".{}.{}.{}.tmp",
            file_name.to_string_lossy(),
            std::process::id(),
            seq
        ));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => break (candidate, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(SkmError::Io(e)),
        }
    };

    let result = (|| -> Result<(), SkmError> {
        file.write_all(content)?;
        if let Some(perms) = existing_perms {
            file.set_permissions(perms)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Check whether `path` is a skill directory (has SKILL.md at root).
pub fn is_skill_dir(path: &Path) -> bool {
    path.is_dir() && path.join("SKILL.md").is_file()
}

/// Reject any symlink anywhere inside `src` (without following symlinks).
pub fn ensure_no_symlinks(src: &Path) -> Result<(), SkmError> {
    let root_meta = fs::symlink_metadata(src)?;
    if root_meta.file_type().is_symlink() {
        return Err(SkmError::SymlinkInSkillTree(src.to_path_buf()));
    }
    if !root_meta.is_dir() {
        return Ok(());
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)?;
        if meta.file_type().is_symlink() {
            return Err(SkmError::SymlinkInSkillTree(path));
        }
        if meta.is_dir() {
            ensure_no_symlinks(&path)?;
        }
    }
    Ok(())
}

/// Every directory under `root` that contains SKILL.md (any nesting depth).
///
/// Symlinks pointing outside `root` are skipped without recursing into them.
pub fn discover_all_skill_dirs(root: &Path) -> Result<Vec<PathBuf>, SkmError> {
    discover_all_skill_dirs_in(root, root)
}

/// Like [`discover_all_skill_dirs`], but checks symlink targets against `boundary` instead
/// of `root` (e.g. a remote pack directory under `$STORE/<pack>` whose symlinks point into
/// `$STORE/.skm/remotes/...`).
pub fn discover_all_skill_dirs_in(root: &Path, boundary: &Path) -> Result<Vec<PathBuf>, SkmError> {
    let mut skills = Vec::new();
    let mut visited = HashSet::new();
    let boundary = boundary.canonicalize().ok();
    if root.is_dir() {
        discover_skill_dirs_walk(root, boundary.as_deref(), false, &mut skills, &mut visited)?;
    }
    skills.sort();
    skills.dedup();
    Ok(skills)
}

/// Like [`discover_all_skill_dirs`], but enforces `boundary` and returns
/// [`SkmError::SymlinkInSkillTree`] if any symlink escapes `boundary`.
pub fn discover_all_skill_dirs_checked(
    root: &Path,
    boundary: &Path,
) -> Result<Vec<PathBuf>, SkmError> {
    let mut skills = Vec::new();
    let mut visited = HashSet::new();
    let boundary_canon = boundary.canonicalize().map_err(SkmError::from)?;
    if root.is_dir() {
        discover_skill_dirs_walk(root, Some(&boundary_canon), true, &mut skills, &mut visited)?;
    }
    skills.sort();
    skills.dedup();
    Ok(skills)
}

fn discover_skill_dirs_walk(
    dir: &Path,
    boundary: Option<&Path>,
    error_on_escape: bool,
    skills: &mut Vec<PathBuf>,
    visited: &mut HashSet<PathBuf>,
) -> Result<(), SkmError> {
    if matches!(
        dir.file_name().and_then(|n| n.to_str()),
        Some(".skm" | ".git")
    ) {
        return Ok(());
    }

    let Ok(canon) = fs::canonicalize(dir) else {
        return Ok(());
    };
    if let Some(boundary) = boundary {
        if !canon.starts_with(boundary) {
            if error_on_escape {
                return Err(SkmError::SymlinkInSkillTree(dir.to_path_buf()));
            }
            return Ok(());
        }
    }
    if !visited.insert(canon) {
        return Ok(());
    }

    if is_skill_dir(dir) {
        skills.push(dir.to_path_buf());
    }

    if !dir.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let file_type = entry.file_type()?;
        if file_type.is_dir() {
            discover_skill_dirs_walk(&path, boundary, error_on_escape, skills, visited)?;
        } else if file_type.is_symlink() {
            let Ok(target_canon) = fs::canonicalize(&path) else {
                continue;
            };
            if let Some(boundary) = boundary {
                if !target_canon.starts_with(boundary) {
                    if error_on_escape {
                        return Err(SkmError::SymlinkInSkillTree(path));
                    }
                    continue;
                }
            }
            if is_skill_dir(&path) {
                if visited.insert(target_canon) {
                    skills.push(path);
                }
            } else if path.is_dir() {
                discover_skill_dirs_walk(&path, boundary, error_on_escape, skills, visited)?;
            }
        }
    }
    Ok(())
}

/// True when `path` is a directory tree that contains skills other than `path` itself alone.
pub fn is_skill_tree(path: &Path) -> bool {
    match discover_all_skill_dirs(path) {
        Ok(skills) => {
            if skills.is_empty() {
                return false;
            }
            if skills.len() > 1 {
                return true;
            }
            !same_path(&skills[0], path)
        }
        Err(_) => false,
    }
}

pub(crate) fn normalize_lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            _ => out.push(comp),
        }
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ac), Ok(bc)) => ac == bc,
        _ => normalize_lexical(a) == normalize_lexical(b),
    }
}

pub(crate) fn paths_equal(a: &Path, b: &Path) -> bool {
    same_path(a, b)
}

/// A bundle is a directory that contains skills at any nesting depth but is not itself
/// a skill root (no root SKILL.md).
pub fn is_skill_bundle(path: &Path) -> bool {
    is_skill_bundle_in(path, path)
}

/// Like [`is_skill_bundle`], checking symlink targets against `boundary`.
pub fn is_skill_bundle_in(path: &Path, boundary: &Path) -> bool {
    if is_skill_dir(path) || !path.is_dir() {
        return false;
    }
    discover_all_skill_dirs_in(path, boundary)
        .map(|dirs| !dirs.is_empty())
        .unwrap_or(false)
}

/// Immediate child directories that each contain SKILL.md at their root.
pub fn list_immediate_skill_dirs(parent: &Path) -> Result<Vec<PathBuf>, SkmError> {
    let mut skills = Vec::new();
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() && is_skill_dir(&path) {
            skills.push(path);
        }
    }
    skills.sort();
    Ok(skills)
}

/// Relative store skill id from a path under the store root.
pub fn path_to_store_skill_id(root: &Path, skill_path: &Path) -> Option<String> {
    let rel = skill_path.strip_prefix(root).ok()?;
    let id = rel.to_string_lossy().replace('\\', "/");
    validate_store_skill_id(&id).ok()?;
    Some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn is_path_inside_rejects_prefix_siblings() {
        let tmp = TempDir::new().unwrap();
        let store = tmp.path().join("store");
        let sibling = tmp.path().join("store-evil");
        let docx = store.join("docx");
        fs::create_dir_all(&docx).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        assert!(!is_path_inside(&store, &sibling));
        assert!(is_path_inside(&store, &docx));
    }

    #[cfg(unix)]
    #[test]
    fn copy_dir_all_rejects_symlinks() {
        let tmp = TempDir::new().unwrap();
        let src = tmp.path().join("src");
        let dst = tmp.path().join("dst");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("SKILL.md"), "# x").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("outside"), src.join("link")).unwrap();

        let err = copy_dir_all(&src, &dst).unwrap_err();
        assert!(matches!(err, SkmError::SymlinkInSkillTree(_)));
    }

    #[test]
    fn profile_name_rejects_traversal() {
        assert!(validate_profile_name("../outside").is_err());
        assert!(validate_profile_name("infra").is_ok());
    }

    #[test]
    fn store_skill_id_allows_nested_paths() {
        assert!(validate_store_skill_id("engineering/tdd").is_ok());
        assert!(validate_store_skill_id("docx").is_ok());
        assert!(validate_store_skill_id("../tdd").is_err());
        assert!(validate_store_skill_id("engineering//tdd").is_err());
        assert!(validate_store_skill_id("Docx").is_err());
    }

    #[test]
    fn reserved_and_leading_dot_names_rejected() {
        assert!(matches!(
            validate_store_entry_name(".skm"),
            Err(SkmError::ReservedName(_))
        ));
        assert!(matches!(
            validate_store_entry_name(".hidden"),
            Err(SkmError::ReservedName(_))
        ));
    }

    #[test]
    fn hash_directory_is_stable_for_same_tree() {
        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("skill");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "# x\n").unwrap();
        let a = hash_directory(&dir).unwrap();
        let b = hash_directory(&dir).unwrap();
        assert_eq!(a, b);
        assert!(a.starts_with("sha256:"));
    }

    #[test]
    fn bundle_lists_immediate_skill_children() {
        let tmp = TempDir::new().unwrap();
        let bundle = tmp.path().join("engineering");
        fs::create_dir_all(bundle.join("tdd")).unwrap();
        fs::create_dir_all(bundle.join("code-review")).unwrap();
        fs::write(bundle.join("README.md"), "# bundle").unwrap();
        fs::write(bundle.join("tdd/SKILL.md"), "# tdd").unwrap();
        fs::write(bundle.join("code-review/SKILL.md"), "# cr").unwrap();

        assert!(!is_skill_dir(&bundle));
        assert!(is_skill_bundle(&bundle));
        let children = list_immediate_skill_dirs(&bundle).unwrap();
        let names: Vec<_> = children
            .iter()
            .filter_map(|p| p.file_name().and_then(|n| n.to_str()))
            .collect();
        assert_eq!(names, vec!["code-review", "tdd"]);
    }

    #[test]
    fn discover_all_skill_dirs_finds_any_depth() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("tree");
        let deep = root.join("a/b/c/skill");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("SKILL.md"), "# deep").unwrap();

        let skills = discover_all_skill_dirs(&root).unwrap();
        assert_eq!(skills.len(), 1);
        assert!(skills[0].ends_with("a/b/c/skill"));
        assert!(is_skill_tree(&root));
    }

    #[test]
    fn is_skill_bundle_recognizes_multi_level_nesting() {
        let tmp = TempDir::new().unwrap();
        let vendor = tmp.path().join("vendor");
        let deep = vendor.join("team/tdd");
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("SKILL.md"), "# tdd").unwrap();

        assert!(
            is_skill_bundle(&vendor),
            "a directory containing a skill nested 2+ levels deep should still be recognized as a bundle"
        );
    }

    #[test]
    fn skill_tree_detects_nested_skill_under_skill() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("parent");
        fs::create_dir_all(root.join("child")).unwrap();
        fs::write(root.join("SKILL.md"), "# parent").unwrap();
        fs::write(root.join("child/SKILL.md"), "# child").unwrap();

        let skills = discover_all_skill_dirs(&root).unwrap();
        assert_eq!(skills.len(), 2);
        assert!(is_skill_tree(&root));
    }

    #[test]
    fn atomic_write_replaces_existing_file() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("profile.toml");
        atomic_write(&path, "version = 1\n").unwrap();
        atomic_write(&path, "version = 2\n").unwrap();
        let body = fs::read_to_string(&path).unwrap();
        assert_eq!(body, "version = 2\n");
        assert!(
            fs::read_dir(tmp.path())
                .unwrap()
                .filter_map(|e| e.ok())
                .all(|e| e.path() == path),
            "temp file should not remain after rename"
        );
    }

    #[test]
    fn paths_equal_distinguishes_nonexistent_paths() {
        let tmp = TempDir::new().unwrap();
        assert!(!paths_equal(
            &tmp.path().join(".claude/skills"),
            &tmp.path().join(".cursor/skills")
        ));
        assert!(paths_equal(
            &tmp.path().join(".claude/skills"),
            &tmp.path().join(".claude/./skills")
        ));
    }

    #[cfg(unix)]
    #[test]
    fn atomic_write_preserves_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("secret.toml");
        fs::write(&path, "old = true\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

        atomic_write(&path, "new = true\n").unwrap();
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert_eq!(fs::read_to_string(&path).unwrap(), "new = true\n");
    }

    #[test]
    fn atomic_write_cleans_temp_file_on_rename_failure() {
        let tmp = TempDir::new().unwrap();
        let dir_path = tmp.path().join("target-is-dir");
        fs::create_dir_all(&dir_path).unwrap();

        assert!(atomic_write(&dir_path, "data").is_err());
        let entries: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .collect();
        assert_eq!(entries, vec![dir_path]);
    }

    #[cfg(unix)]
    #[test]
    fn discover_all_skill_dirs_handles_symlink_loops() {
        let tmp = TempDir::new().unwrap();
        let root = tmp.path().join("root");
        fs::create_dir_all(root.join("skill")).unwrap();
        fs::write(root.join("skill/SKILL.md"), "# ok").unwrap();
        std::os::unix::fs::symlink(&root, root.join("loop")).unwrap();

        let skills = discover_all_skill_dirs(&root).unwrap();
        assert_eq!(skills.len(), 1);
        assert!(skills[0].ends_with("skill"));
    }

    #[test]
    fn hash_directory_skips_git_and_distinguishes_boundaries() {
        let tmp = TempDir::new().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        fs::create_dir_all(a.join(".git")).unwrap();
        fs::create_dir_all(&b).unwrap();
        fs::write(a.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        fs::write(a.join("ab"), "c").unwrap();
        fs::write(b.join("a"), "bc").unwrap();
        assert_ne!(hash_directory(&a).unwrap(), hash_directory(&b).unwrap());

        fs::write(a.join(".git/HEAD"), "changed\n").unwrap();
        let before = hash_directory(&a).unwrap();
        fs::write(a.join(".git/config"), "foo").unwrap();
        assert_eq!(before, hash_directory(&a).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn is_path_inside_rejects_dangling_symlink_outside_base() {
        let tmp = TempDir::new().unwrap();
        let store = tmp.path().join("store");
        fs::create_dir_all(&store).unwrap();
        let link = store.join("escape");
        std::os::unix::fs::symlink(tmp.path().join("nonexistent-outside"), &link).unwrap();
        assert!(!is_path_inside(&store, &link));
    }
}
