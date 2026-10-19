//! Assembly 存储：单文件 JSON（`data/assemblies.json`）。
//!
//! 与卡片的一卡一文件不同，组合是「组织方式」而非知识实体，数量小、
//! 整体读改，单文件即可。文件不存在 = 尚无组合（空列表，不报错）。

use crate::card::Assembly;
use std::fs;
use std::path::Path;

/// 从单文件加载全部组合。文件不存在或解析失败时返回空列表（不阻断启动）。
pub fn load_assemblies(path: &Path) -> Vec<Assembly> {
    match fs::read_to_string(path) {
        Ok(data) => serde_json::from_str::<Vec<Assembly>>(&data).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// 把全部组合写回单文件（整体覆写）。
pub fn save_assemblies(path: &Path, assemblies: &[Assembly]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, serde_json::to_string_pretty(assemblies).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Assembly, AssemblyKind};
    use crate::id::NoteId;

    fn id(s: &str) -> crate::card::CardId {
        NoteId::Timestamp(s.into())
    }

    fn now() -> chrono::DateTime<chrono::Utc> {
        chrono::DateTime::parse_from_rfc3339("2026-10-18T10:00:00Z")
            .unwrap()
            .with_timezone(&chrono::Utc)
    }

    #[test]
    fn load_missing_file_returns_empty() {
        let dir = std::env::temp_dir().join("emptynotes-test-missing");
        let _ = fs::remove_dir_all(&dir);
        assert!(load_assemblies(&dir.join("assemblies.json")).is_empty());
    }

    #[test]
    fn save_then_load_roundtrip() {
        let dir = std::env::temp_dir().join("emptynotes-test-asm-roundtrip");
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("assemblies.json");
        let mut a = Assembly::workspace(id("asm-1"), "理解如何发生", Some("理解？".into()), now());
        a.add_card(id("c1"), now());
        save_assemblies(&path, std::slice::from_ref(&a)).unwrap();
        let loaded = load_assemblies(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0], a);
        assert_eq!(loaded[0].kind, AssemblyKind::Workspace);
        let _ = fs::remove_dir_all(&dir);
    }
}
