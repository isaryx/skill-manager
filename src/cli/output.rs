use std::io::{self, Write};

use serde::Serialize;

use crate::error::SkmError;

#[derive(Debug, Serialize)]
pub struct StatusJson<'a> {
    pub agents: Vec<StatusAgentJson<'a>>,
    pub profiles: &'a [String],
}

/// One target agent's placements. Reported per agent because a foreign entry can block a skill
/// in one agent's directory while it links fine in another's.
#[derive(Debug, Serialize)]
pub struct StatusAgentJson<'a> {
    pub agent: &'a str,
    pub skills_path: String,
    pub skills: Vec<StatusSkillJson>,
    pub conflicts: Vec<StatusConflictJson>,
}

#[derive(Debug, Serialize)]
pub struct StatusSkillJson {
    pub name: String,
    pub store_id: String,
    pub source: String,
    pub source_type: String,
}

#[derive(Debug, Serialize)]
pub struct StatusConflictJson {
    pub name: String,
    pub store_id: String,
    pub reason: &'static str,
}

#[derive(Debug, Serialize)]
pub struct LsJson {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profiles: Option<Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct SearchJson<T: Serialize> {
    pub results: Vec<T>,
}

#[derive(Debug, Serialize)]
pub struct PackJson {
    pub name: String,
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skills_root: Option<String>,
    pub skill_count: usize,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
}

pub fn write_json<T: Serialize>(value: &T) -> Result<(), SkmError> {
    let line = serde_json::to_string(value)
        .map_err(|e| SkmError::Usage(format!("failed to encode JSON: {e}")))?;
    write_stdout_line(&line)
}

fn write_stdout_line(line: &str) -> Result<(), SkmError> {
    match writeln!(io::stdout().lock(), "{line}") {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        Err(e) => Err(SkmError::Io(e)),
    }
}
