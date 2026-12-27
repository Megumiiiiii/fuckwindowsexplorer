pub mod disk;
pub mod finders;
pub mod history;
pub mod safety;
pub mod scanner;

use std::path::PathBuf;
use chrono::Utc;

use crate::models::{
    AppSettings, RemovalSession, RemovedItemRecord, TrashMoveRequest, TrashMoveResult,
};

pub fn move_items_to_trash(
    items: Vec<TrashMoveRequest>,
    settings: &AppSettings,
) -> TrashMoveResult {
    let mut moved_records = Vec::new();
    let mut failed = Vec::new();
    let mut freed_bytes: u64 = 0;
    let now = Utc::now().to_rfc3339();

    for req in items {
        let path = PathBuf::from(&req.path);
        match safety::move_to_recycle_bin(&path, &settings.never_touch) {
            Ok(()) => {
                freed_bytes = freed_bytes.saturating_add(req.size_bytes);
                moved_records.push(RemovedItemRecord {
                    id: format!(
                        "{}-{}",
                        Utc::now().timestamp_nanos_opt().unwrap_or(0),
                        req.path
                    ),
                    name: req.name,
                    original_path: req.path,
                    size_bytes: req.size_bytes,
                    category: req.category,
                    removed_at: now.clone(),
                    restored: false,
                });
            }
            Err(err) => failed.push(err),
        }
    }

    let moved_count = moved_records.len();
    let session = if !moved_records.is_empty() {
        let s = RemovalSession {
            id: format!("session-{}", Utc::now().timestamp_millis()),
            created_at: now,
            total_bytes: freed_bytes,
            items: moved_records,
        };
        let _ = history::append_session(s.clone());
        Some(s)
    } else {
        None
    };

    TrashMoveResult {
        moved_count,
        freed_bytes,
        failed,
        session,
    }
}
