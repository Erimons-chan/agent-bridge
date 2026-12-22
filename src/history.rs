// Copyright (c) 2026 Erimons-chan
// SPDX-License-Identifier: MIT
// Created: 2026-12-22

//! Opt-in transfer audit log: ~/.agent-bridge/history.jsonl (append-only).
//! Metadata only — never the pairing code itself and never payload content.
//! Enabled per transfer with `recv --log` / `send --log`.

use anyhow::{Context, Result};
use serde::Serialize;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// One transfer event. `dir` is "recv" or "send"; `result` is
/// "ok", "rejected" (operator declined) or "wrong-code" (auth failure).
#[derive(Serialize)]
pub struct Entry {
    pub dir: &'static str,
    pub fp: String,
    pub kind: String,
    pub name: Option<String>,
    pub size: u64,
    pub peer: String,
    pub sha256: String,
    pub dest: Option<String>,
    pub result: &'static str,
}

/// Base directory for all local state. `AGENT_BRIDGE_HOME` overrides the
/// default ~/.agent-bridge (used by tests and portable setups).
pub fn base_dir() -> Result<PathBuf> {
    if let Ok(p) = std::env::var("AGENT_BRIDGE_HOME") {
        return Ok(PathBuf::from(p));
    }
    let home = dirs::home_dir().context("cannot locate home directory")?;
    Ok(home.join(".agent-bridge"))
}

pub fn history_path() -> Result<PathBuf> {
    Ok(base_dir()?.join("history.jsonl"))
}

pub fn append(entry: &Entry) -> Result<()> {
    append_to(&history_path()?, entry)
}

pub fn append_to(path: &Path, entry: &Entry) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut line = serde_json::to_value(entry)?;
    line["ts"] = serde_json::json!(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs());
    // Serialize the full line (incl. newline) and write it in one call:
    // concurrent senders/receivers append concurrently, and O_APPEND makes
    // a single write atomic, while writeln!'s fragmented writes interleave.
    let mut buf = serde_json::to_string(&line)?;
    buf.push('\n');
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    f.write_all(buf.as_bytes())?;
    Ok(())
}

/// Most recent `limit` entries, oldest first. Missing file = empty history.
pub fn recent(limit: usize) -> Result<Vec<serde_json::Value>> {
    recent_from(&history_path()?, limit)
}

pub fn recent_from(path: &Path, limit: usize) -> Result<Vec<serde_json::Value>> {
    let Ok(content) = fs::read_to_string(path) else {
        return Ok(Vec::new());
    };
    let entries: Vec<serde_json::Value> = content
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect();
    let skip = entries.len().saturating_sub(limit);
    Ok(entries.into_iter().skip(skip).collect())
}

/// Format unix seconds as "YYYY-MM-DD HH:MM:SSZ" (UTC, no external deps).
pub fn utc_string(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil-from-days algorithm (Howard Hinnant), valid for all unix dates.
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}Z", y, mo, d, h, m, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_format_known_dates() {
        assert_eq!(utc_string(0), "1970-01-01 00:00:00Z");
        assert_eq!(utc_string(1735689600), "2025-01-01 00:00:00Z");
        assert_eq!(utc_string(951782400), "2000-02-29 00:00:00Z");
    }

    #[test]
    fn append_and_recent_roundtrip() {
        let path = std::env::temp_dir().join(format!(
            "agent-bridge-history-test-{}.jsonl",
            std::process::id()
        ));
        let _ = fs::remove_file(&path);
        let mk = |dir: &'static str| Entry {
            dir,
            fp: "abcd1234abcd1234".into(),
            kind: "text".into(),
            name: None,
            size: 3,
            peer: "127.0.0.1:1".into(),
            sha256: "x".repeat(64),
            dest: None,
            result: "ok",
        };
        append_to(&path, &mk("recv")).unwrap();
        append_to(&path, &mk("send")).unwrap();
        let all = recent_from(&path, 10).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0]["dir"], "recv");
        assert_eq!(all[1]["dir"], "send");
        assert!(all[1]["ts"].as_u64().unwrap() > 0);
        let last = recent_from(&path, 1).unwrap();
        assert_eq!(last.len(), 1);
        assert_eq!(last[0]["dir"], "send");
        let _ = fs::remove_file(&path);
    }
}
