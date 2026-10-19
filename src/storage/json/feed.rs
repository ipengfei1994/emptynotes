//! feed 状态存储：单文件 JSON（`data/feed_state.json`）。
//!
//! 记录「今日已重映哪些卡 / 上次重映日期」，避免每天重复推同一批旧卡。
//! 文件不存在 = 尚无状态（空，不报错）。

use crate::card::CardId;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// feed（今日重映）的运行状态。
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
pub struct FeedState {
    /// 上次重映日期（`%Y-%m-%d`），用于判断「今天是否已经重映过」。
    #[serde(default)]
    pub last_date: String,
    /// 当天已推出的卡 ID 列表（去重提示，不强制排除）。
    #[serde(default)]
    pub shown: Vec<CardId>,
}

/// 从单文件加载 feed 状态。文件不存在或解析失败返回默认空状态（不阻断启动）。
pub fn load_feed_state(path: &Path) -> FeedState {
    match fs::read_to_string(path) {
        Ok(data) => serde_json::from_str::<FeedState>(&data).unwrap_or_default(),
        Err(_) => FeedState::default(),
    }
}

/// 把 feed 状态写回单文件（整体覆写）。
pub fn save_feed_state(path: &Path, state: &FeedState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(state).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::NoteId;

    fn id(s: &str) -> CardId {
        NoteId::Timestamp(s.into())
    }

    #[test]
    fn load_missing_file_returns_default() {
        let dir = std::env::temp_dir().join("emptynotes-test-feed-missing");
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            load_feed_state(&dir.join("feed_state.json")),
            FeedState::default()
        );
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = std::env::temp_dir().join("emptynotes-test-feed-roundtrip");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("feed_state.json");
        let mut s = FeedState::default();
        s.last_date = "2026-10-19".into();
        s.shown = vec![id("c1"), id("c2")];
        save_feed_state(&path, &s).unwrap();
        let loaded = load_feed_state(&path);
        assert_eq!(loaded, s);
        let _ = fs::remove_dir_all(&dir);
    }
}
