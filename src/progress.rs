use std::io::{self, Write};

use dialoguer::console::style;

use crate::color::color_stderr;
use crate::config::home_dir;

/// Replace ASCII/Unicode control characters so untrusted strings cannot inject ANSI escapes.
pub fn sanitize_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { '\u{fffd}' } else { c })
        .collect()
}

pub fn step(msg: impl AsRef<str>) {
    let msg = sanitize_text(msg.as_ref());
    let mut out = io::stderr().lock();
    if color_stderr() {
        let _ = writeln!(out, "{}", style(format!("  {msg}")).dim());
    } else {
        let _ = writeln!(out, "  {msg}");
    }
}

/// A problem the command worked around rather than failed on.
///
/// Unindented and undimmed, unlike [`step`]: this is not progress narration, and it has to stay
/// legible in the middle of a run that otherwise succeeded. Matches `print_error`'s `error:`
/// shape so the two read as the same family.
pub fn warn(msg: impl AsRef<str>) {
    let msg = sanitize_text(msg.as_ref());
    let mut out = io::stderr().lock();
    if color_stderr() {
        let _ = writeln!(out, "{} {msg}", style("warning:").yellow().bold());
    } else {
        let _ = writeln!(out, "warning: {msg}");
    }
}

pub fn added(skill: &str) {
    step(format!("added {skill}"));
}

pub fn wired(skill: &str, dry_run: bool) {
    if dry_run {
        step(format!("(dry-run) + {skill}"));
    } else {
        diff_line('+', skill, true);
    }
}

pub fn unwired(skill: &str, dry_run: bool) {
    if dry_run {
        step(format!("(dry-run) - {skill}"));
    } else {
        diff_line('-', skill, false);
    }
}

pub fn skipped_conflict(skill: &str, dry_run: bool) {
    if dry_run {
        step(format!("(dry-run) skipped {skill} (conflicted)"));
    } else {
        step(format!("skipped {skill} (conflicted)"));
    }
}

fn diff_line(sign: char, skill: &str, added: bool) {
    let line = format!("  {sign} {}", sanitize_text(skill));
    let mut out = io::stderr().lock();
    if color_stderr() {
        let styled = if added {
            style(&line).green()
        } else {
            style(&line).red()
        };
        let _ = writeln!(out, "{styled}");
    } else {
        let _ = writeln!(out, "{line}");
    }
}

pub fn display_path(path: &std::path::Path) -> String {
    if let Ok(home) = home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            return format!("~/{}", rel.to_string_lossy());
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_path_shortens_home() {
        let home = home_dir().unwrap();
        let path = home.join(".skill-store/local/demo");
        assert_eq!(display_path(&path), "~/.skill-store/local/demo");
    }

    #[test]
    fn sanitize_text_replaces_ansi_escape() {
        assert_eq!(
            sanitize_text("ok\x1b[31mred\n"),
            "ok\u{fffd}[31mred\u{fffd}"
        );
    }
}
