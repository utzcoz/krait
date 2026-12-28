// SPDX-License-Identifier: GPL-3.0-only

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpoolEvent {
    AchievementUpdate { id: String, percent: u32 },
    AchievementShowUi,
    GameEvent { name: String, increment: u32 },
    SaveDirty { container: String },
}

fn sanitize_field(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\n' | '\r' | '|' => ' ',
            _ => c,
        })
        .collect()
}

pub fn format_spool_line(event: &SpoolEvent) -> String {
    match event {
        SpoolEvent::AchievementUpdate { id, percent } => {
            format!(
                "ACH_UPDATE|{}|{}\n",
                sanitize_field(id),
                (*percent).min(100)
            )
        }
        SpoolEvent::AchievementShowUi => "ACH_SHOW_UI\n".to_owned(),
        SpoolEvent::GameEvent { name, increment } => {
            format!("GAME_EVENT|{}|{}\n", sanitize_field(name), increment)
        }
        SpoolEvent::SaveDirty { container } => {
            format!("SAVE_DIRTY|{}\n", sanitize_field(container))
        }
    }
}

pub fn parse_spool_line(line: &str) -> Option<SpoolEvent> {
    let trimmed = line.trim_end_matches(['\r', '\n']);
    if trimmed.is_empty() {
        return None;
    }
    let mut parts = trimmed.split('|');
    let kind = parts.next()?;
    match kind {
        "ACH_UPDATE" => {
            let id = parts.next()?.trim();
            if id.is_empty() {
                return None;
            }
            let pct = parts.next()?.trim().parse::<u32>().ok()?.min(100);
            Some(SpoolEvent::AchievementUpdate {
                id: id.to_owned(),
                percent: pct,
            })
        }
        "ACH_SHOW_UI" => Some(SpoolEvent::AchievementShowUi),
        "GAME_EVENT" => {
            let name = parts.next()?.trim();
            if name.is_empty() {
                return None;
            }
            let inc = parts
                .next()
                .and_then(|v| v.trim().parse::<u32>().ok())
                .unwrap_or(1);
            Some(SpoolEvent::GameEvent {
                name: name.to_owned(),
                increment: inc,
            })
        }
        "SAVE_DIRTY" => {
            let container = parts.next().unwrap_or("").trim();
            Some(SpoolEvent::SaveDirty {
                container: container.to_owned(),
            })
        }
        _ => None,
    }
}

pub fn append_spool_event(path: &Path, event: &SpoolEvent) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    file.write_all(format_spool_line(event).as_bytes())?;
    file.flush()
}

pub struct SpoolReader {
    path: PathBuf,
    offset: u64,
}

impl SpoolReader {
    pub fn new(path: PathBuf) -> Self {
        Self { path, offset: 0 }
    }

    pub fn poll(&mut self) -> Vec<SpoolEvent> {
        let Ok(meta) = fs::metadata(&self.path) else {
            return Vec::new();
        };
        if meta.len() < self.offset {
            self.offset = 0;
        }
        if meta.len() == self.offset {
            return Vec::new();
        }
        let Ok(mut file) = File::open(&self.path) else {
            return Vec::new();
        };
        if file.seek(SeekFrom::Start(self.offset)).is_err() {
            return Vec::new();
        }
        let mut buf = Vec::new();
        if file.read_to_end(&mut buf).is_err() {
            return Vec::new();
        }
        let Some(last_nl) = buf.iter().rposition(|&b| b == b'\n') else {
            return Vec::new();
        };
        let complete = &buf[..=last_nl];
        self.offset += complete.len() as u64;
        let text = String::from_utf8_lossy(complete);
        text.lines().filter_map(parse_spool_line).collect()
    }
}
