use rusqlite::{Connection, params};
use serde::Deserialize;
use std::{path::Path, time::Duration};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Letter {
    subject: String,
    source: String,
    kind: String,
    body: String,
}

pub enum Failure {
    Invalid,
    Storage,
}

pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS letters(
        id INTEGER PRIMARY KEY AUTOINCREMENT, created INTEGER NOT NULL DEFAULT (unixepoch()),
        subject TEXT NOT NULL, source TEXT NOT NULL, project TEXT NOT NULL,
        kind TEXT NOT NULL, body TEXT NOT NULL, unread INTEGER DEFAULT 1, archived INTEGER DEFAULT 0);
        CREATE INDEX IF NOT EXISTS folder ON letters(archived,id);
        CREATE INDEX IF NOT EXISTS unread ON letters(archived,unread,id);")?;
    Ok(db)
}

pub fn deliver(path: &Path, args: serde_json::Value, project: &str) -> Result<(), Failure> {
    let l: Letter = serde_json::from_value(args).map_err(|_| Failure::Invalid)?;
    let valid = |s: &str, max| {
        !s.trim().is_empty()
            && s.chars().count() <= max
            && !s.chars().any(|c| {
                c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{202a}'..='\u{202e}')
            })
    };
    if !valid(&l.subject, 120)
        || !valid(&l.source, 80)
        || !matches!(l.kind.as_str(), "result" | "decision" | "blocked")
        || l.body.trim().is_empty()
        || l.body.chars().count() > 3800
        || l.body
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(Failure::Invalid);
    }
    open(path)
        .and_then(|db| {
            db.execute(
                "INSERT INTO letters(subject,source,project,kind,body) VALUES(?,?,?,?,?)",
                params![
                    l.subject.trim(),
                    l.source.trim(),
                    project,
                    l.kind,
                    l.body.trim()
                ],
            )
        })
        .map_err(|_| Failure::Storage)?;
    Ok(())
}
