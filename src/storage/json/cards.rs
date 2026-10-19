//! 卡片存储：单文件 JSON（`data/cards.json`）。
//!
//! 取代旧的「一卡一文件 + inbox/archive 双目录」模型：卡片是唯一实体，
//! 没有收件箱与归档的位置之分——状态是卡上的细标记（`CardStatus`），不是卡的位置。
//! 组合（Assembly）同构单文件，见 [`super::assemblies`]。
//! 文件不存在或解析失败 = 空库（不阻断启动）。

use crate::card::Card;
use std::fs;
use std::path::Path;

/// 从单文件加载全部卡片。文件不存在或解析失败时返回空列表（不阻断启动）。
pub fn load_cards(path: &Path) -> Vec<Card> {
    match fs::read_to_string(path) {
        Ok(data) => serde_json::from_str::<Vec<Card>>(&data).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// 把全部卡片写回单文件（整体覆写）。
pub fn save_cards(path: &Path, cards: &[Card]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(cards).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{CardKind, Provenance};
    use crate::id::NoteId;

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-10-19T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    #[test]
    fn load_missing_file_returns_empty() {
        let dir = std::env::temp_dir().join("emptynotes-test-cards-missing");
        let _ = fs::remove_dir_all(&dir);
        assert!(load_cards(&dir.join("cards.json")).is_empty());
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = std::env::temp_dir().join("emptynotes-test-cards-roundtrip");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("cards.json");
        let card = Card::new(
            NoteId::Luhmann("21/3a1".into()),
            CardKind::Permanent,
            "论提问的质量",
            Provenance::manual(now()),
            now(),
        );
        save_cards(&path, std::slice::from_ref(&card)).unwrap();
        let loaded = load_cards(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], card);
        let _ = fs::remove_dir_all(&dir);
    }
}
