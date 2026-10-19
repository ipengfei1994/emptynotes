use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 来源（PRD §3.1 解剖标记 #8：来源 = provenance）。
///
/// 原文是证据，理解才是知识。出处卡（[`CardKind::Source`](super::CardKind::Source)）永不修改、只引用。
///
/// `source_kind` 即本模块的 [`SourceKind`]（已从旧 `models::material` 上提，旧模块已删除）。
///
/// `location` / `media_path` 是捕捉层的 best-effort 自动带字段：
/// - `location`：前台窗口的 URL / 文件路径（best-effort，深链提取需 UIA/COM，暂为占位）。
/// - `media_path`：截图等原始素材落盘路径（DIB→BMP 存入 `data/_raw/<id>/`）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Provenance {
    /// 捕获方式。
    pub source_kind: super::SourceKind,
    /// 来源标题（文章标题等）。
    pub title: Option<String>,
    /// 来源 URL（若有）。
    pub url: Option<String>,
    /// 捕获时前台 App 名（选中即捕自动记录）。
    pub app: Option<String>,
    /// 捕获时窗口标题。
    pub window: Option<String>,
    /// best-effort 出处坐标：前台窗口的 URL / 文件路径（提取深度有限，详见 `platform::foreground_location`）。
    #[serde(default)]
    pub location: Option<String>,
    /// 原始素材（截图等）落盘路径；文本捕获为 `None`。
    #[serde(default)]
    pub media_path: Option<String>,
    /// 捕获时间（自动记录，用户不可编辑）。
    pub captured_at: DateTime<Utc>,
}

impl Provenance {
    /// 构造一条手动来源（无外部出处）。
    pub fn manual(captured_at: DateTime<Utc>) -> Self {
        Provenance {
            source_kind: super::SourceKind::Manual,
            title: None,
            url: None,
            app: None,
            window: None,
            location: None,
            media_path: None,
            captured_at,
        }
    }
}
