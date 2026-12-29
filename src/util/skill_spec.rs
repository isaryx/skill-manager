use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::Serialize;

use crate::error::SkmError;
use crate::progress;

const MAX_NAME_LEN: usize = 64;
const MAX_DESCRIPTION_LEN: usize = 1024;
const MAX_COMPATIBILITY_LEN: usize = 500;

#[derive(Debug, Clone, Serialize)]
pub struct SkillValidationReport {
    pub path: String,
    pub valid: bool,
    pub issues: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
struct SkillFrontmatter {
    name: Option<String>,
    description: Option<String>,
    compatibility: Option<String>,
}

/// Validate a skill directory (or a path to `SKILL.md`) against the Agent Skills spec.
pub fn validate_skill_spec(path: &Path) -> SkillValidationReport {
    validate_skill_spec_with_expected(path, None)
}

fn validate_skill_spec_with_expected(
    path: &Path,
    expected_name: Option<&str>,
) -> SkillValidationReport {
    let skill_dir = resolve_skill_root(path);
    let issues = spec_issues(&skill_dir, expected_name);
    SkillValidationReport {
        path: skill_dir.display().to_string(),
        valid: issues.is_empty(),
        issues,
    }
}

/// Validate every skill directory and warn or fail depending on `strict`.
pub fn check_skill_specs(skill_dirs: &[PathBuf], strict: bool) -> Result<(), SkmError> {
    check_skill_specs_with_rename(skill_dirs, strict, None, false)
}

/// Validate skills before import. A name/frontmatter mismatch always fails; other issues warn
/// unless `strict`.
pub fn check_skill_specs_for_import(
    skill_dirs: &[PathBuf],
    strict: bool,
    rename_to: Option<&str>,
) -> Result<(), SkmError> {
    check_skill_specs_with_rename(skill_dirs, strict, rename_to, true)
}

fn check_skill_specs_with_rename(
    skill_dirs: &[PathBuf],
    strict: bool,
    rename_to: Option<&str>,
    fail_on_name_mismatch: bool,
) -> Result<(), SkmError> {
    let mut has_blocking = false;
    let reports = skill_dirs
        .iter()
        .map(|dir| {
            let skill_root = resolve_skill_root(dir);
            let parsed = parse_skill_md(&skill_root.join("SKILL.md"));
            let expected = if skill_dirs.len() == 1 {
                let dir_name = dir.file_name().and_then(|name| name.to_str());
                match rename_to {
                    None => dir_name,
                    Some(rename) => {
                        let declared = parsed.as_ref().ok().and_then(|fm| fm.name.as_deref());
                        if declared == dir_name {
                            dir_name
                        } else {
                            Some(rename)
                        }
                    }
                }
            } else {
                dir.file_name().and_then(|name| name.to_str())
            };
            let (issues, name_mismatch) = spec_issues_from_parsed(&skill_root, parsed, expected);
            if name_mismatch {
                has_blocking = true;
            }
            SkillValidationReport {
                path: skill_root.display().to_string(),
                valid: issues.is_empty(),
                issues,
            }
        })
        .filter(|report| !report.valid)
        .collect::<Vec<_>>();

    for report in &reports {
        for issue in &report.issues {
            progress::warn(format!("{}: {}", report.path, issue));
        }
    }

    if (strict || (fail_on_name_mismatch && has_blocking)) && !reports.is_empty() {
        let paths = reports
            .iter()
            .map(|report| report.path.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(SkmError::SkillSpecInvalid(paths));
    }

    Ok(())
}

fn resolve_skill_root(path: &Path) -> PathBuf {
    let dir = if path.file_name().and_then(|name| name.to_str()) == Some("SKILL.md") {
        match path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => PathBuf::from("."),
        }
    } else {
        path.to_path_buf()
    };
    dir.canonicalize().unwrap_or(dir)
}

fn spec_issues(skill_dir: &Path, expected_name: Option<&str>) -> Vec<String> {
    let skill_file = skill_dir.join("SKILL.md");
    if !skill_file.is_file() {
        return vec![format!("SKILL.md not found in {}", skill_dir.display())];
    }

    let parsed = parse_skill_md(&skill_file);
    let (issues, _) = spec_issues_from_parsed(skill_dir, parsed, expected_name);
    issues
}

fn spec_issues_from_parsed(
    skill_dir: &Path,
    parsed: Result<SkillFrontmatter, String>,
    expected_name: Option<&str>,
) -> (Vec<String>, bool) {
    let skill_file = skill_dir.join("SKILL.md");
    if !skill_file.is_file() {
        return (
            vec![format!("SKILL.md not found in {}", skill_dir.display())],
            false,
        );
    }

    let frontmatter = match parsed {
        Ok(frontmatter) => frontmatter,
        Err(err) => return (vec![err], false),
    };

    let expected = expected_name.or_else(|| skill_dir.file_name().and_then(|name| name.to_str()));
    let expected = expected.unwrap_or_default();
    validate_frontmatter(&frontmatter, expected)
}

fn parse_skill_md(path: &Path) -> Result<SkillFrontmatter, String> {
    let raw =
        fs::read_to_string(path).map_err(|err| format!("reading {}: {}", path.display(), err))?;
    let content = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    let mut lines = content.split('\n');
    let Some(first) = lines.next() else {
        return Err(format!(
            "{}: missing YAML frontmatter (must start with ---)",
            path.display()
        ));
    };
    if first.trim_end_matches('\r') != "---" {
        return Err(format!(
            "{}: missing YAML frontmatter (must start with ---)",
            path.display()
        ));
    }

    let mut yaml_lines = Vec::new();
    let mut found_end = false;
    for line in lines {
        if line.trim_end_matches(['\r', ' ', '\t']) == "---" {
            found_end = true;
            break;
        }
        yaml_lines.push(line.trim_end_matches('\r'));
    }
    if !found_end {
        return Err(format!(
            "{}: missing closing --- for frontmatter",
            path.display()
        ));
    }
    let yaml = yaml_lines.join("\n");

    serde_saphyr::from_str(&yaml)
        .map_err(|err| format!("{}: invalid frontmatter YAML: {}", path.display(), err))
}

/// Read the searchable description from a skill's YAML frontmatter.
///
/// Invalid or legacy skill files remain indexable by ID and simply have no description.
pub fn read_description(skill_dir: &Path) -> Option<String> {
    parse_skill_md(&skill_dir.join("SKILL.md"))
        .ok()
        .and_then(|frontmatter| frontmatter.description)
}

fn validate_frontmatter(
    frontmatter: &SkillFrontmatter,
    expected_name: &str,
) -> (Vec<String>, bool) {
    let mut issues = Vec::new();
    let mut name_mismatch = false;

    match frontmatter.name.as_deref() {
        None => issues.push("name: required field is missing".to_string()),
        Some(name) if name.trim().is_empty() => {
            issues.push("name: required field is missing".to_string())
        }
        Some(name) => {
            if name != expected_name {
                name_mismatch = true;
                issues.push(format!(
                    "name: \"{name}\" does not match directory name \"{expected_name}\""
                ));
            }
            if name.chars().count() > MAX_NAME_LEN {
                issues.push("name: exceeds 64 characters".to_string());
            }
            if name.contains("--") {
                issues.push("name: must not contain consecutive hyphens".to_string());
            } else if !is_valid_spec_name(name) {
                issues.push(format!(
                    "name: \"{name}\" must be lowercase letters, numbers, and single hyphens"
                ));
            }
        }
    }

    match frontmatter.description.as_deref() {
        None => issues.push("description: required field is missing".to_string()),
        Some(description) if description.trim().is_empty() => {
            issues.push("description: required field is missing".to_string())
        }
        Some(description) if description.chars().count() > MAX_DESCRIPTION_LEN => {
            issues.push("description: exceeds 1024 characters".to_string());
        }
        _ => {}
    }

    if let Some(compatibility) = frontmatter.compatibility.as_deref() {
        if compatibility.trim().is_empty() {
            issues.push("compatibility: must not be empty when present".to_string());
        } else if compatibility.chars().count() > MAX_COMPATIBILITY_LEN {
            issues.push("compatibility: exceeds 500 characters".to_string());
        }
    }

    (issues, name_mismatch)
}

/// `^[a-z0-9][a-z0-9]*(-[a-z0-9]+)*$` (allows digit-leading names like `2fa`).
fn is_valid_spec_name(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(ch) if ch.is_ascii_lowercase() || ch.is_ascii_digit() => {}
        _ => return false,
    }

    while let Some(ch) = chars.next() {
        if ch == '-' {
            match chars.next() {
                Some(next) if next.is_ascii_lowercase() || next.is_ascii_digit() => {}
                _ => return false,
            }
        } else if !ch.is_ascii_lowercase() && !ch.is_ascii_digit() {
            return false;
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skill_md(dir: &Path, contents: &str) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("SKILL.md"), contents).unwrap();
    }

    #[test]
    fn valid_skill_passes() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo-skill");
        write_skill_md(
            &skill,
            "---\nname: demo-skill\ndescription: Does demo things when you need a demo.\n---\n",
        );

        let report = validate_skill_spec(&skill);
        assert!(report.valid, "issues: {:?}", report.issues);
    }

    #[test]
    fn missing_frontmatter_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(&skill, "# demo\n");

        let report = validate_skill_spec(&skill);
        assert!(!report.valid);
        assert!(report.issues[0].contains("missing YAML frontmatter"));
    }

    #[test]
    fn name_must_match_directory() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(
            &skill,
            "---\nname: other\ndescription: A long enough description for the demo skill.\n---\n",
        );

        let report = validate_skill_spec(&skill);
        assert!(report
            .issues
            .iter()
            .any(|issue| issue.contains("does not match directory")));
    }

    #[test]
    fn description_is_required() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(&skill, "---\nname: demo\n---\n");

        let report = validate_skill_spec(&skill);
        assert!(report
            .issues
            .iter()
            .any(|issue| issue == "description: required field is missing"));
    }

    #[test]
    fn accepts_path_to_skill_md_file() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(
            &skill,
            "---\nname: demo\ndescription: Validates when the argument is SKILL.md itself.\n---\n",
        );

        let report = validate_skill_spec(&skill.join("SKILL.md"));
        assert!(report.valid);
    }

    #[test]
    fn reads_description_for_indexing() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(
            &skill,
            "---\nname: demo\ndescription: Finds deployment documentation.\n---\n",
        );

        assert_eq!(
            read_description(&skill).as_deref(),
            Some("Finds deployment documentation.")
        );
    }

    #[test]
    fn strict_mode_fails_when_invalid() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(&skill, "# no frontmatter\n");

        assert!(check_skill_specs(std::slice::from_ref(&skill), false).is_ok());
        assert!(matches!(
            check_skill_specs(&[skill], true),
            Err(SkmError::SkillSpecInvalid(_))
        ));
    }

    #[test]
    fn import_fails_on_name_directory_mismatch_without_strict() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(
            &skill,
            "---\nname: other\ndescription: A long enough description for the demo skill.\n---\n",
        );

        assert!(matches!(
            check_skill_specs_for_import(&[skill], false, None),
            Err(SkmError::SkillSpecInvalid(_))
        ));
    }

    #[test]
    fn import_allows_rename_with_as_name() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("source");
        write_skill_md(
            &skill,
            "---\nname: renamed\ndescription: A long enough description for the demo skill.\n---\n",
        );

        assert!(check_skill_specs_for_import(&[skill], false, Some("renamed")).is_ok());
    }

    #[test]
    fn parses_crlf_and_bom_frontmatter_and_digit_names() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("2fa-helper");
        write_skill_md(
            &skill,
            "\u{feff}---\r\nname: 2fa-helper\r\ndescription: Helps with 2FA codes.\r\n---\r\n# 2fa\r\n",
        );

        let report = validate_skill_spec(&skill);
        assert!(report.valid, "issues: {:?}", report.issues);
    }

    #[test]
    fn counts_unicode_chars_not_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        let desc = "é".repeat(600); // 1200 UTF-8 bytes, 600 chars (< 1024)
        write_skill_md(
            &skill,
            &format!("---\nname: demo\ndescription: {desc}\n---\n"),
        );

        let report = validate_skill_spec(&skill);
        assert!(report.valid, "issues: {:?}", report.issues);
    }

    #[test]
    fn rejects_whitespace_only_description() {
        let dir = tempfile::tempdir().unwrap();
        let skill = dir.path().join("demo");
        write_skill_md(&skill, "---\nname: demo\ndescription: \"   \"\n---\n");

        let report = validate_skill_spec(&skill);
        assert!(!report.valid);
    }
}
