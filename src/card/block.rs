use serde::{Deserialize, Serialize};

/// 卡片正文块（PRD §3.1 解剖标记 #7：正文 = 自己的话）。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    /// 块内容：正文文本 / 摘录原文 / 标注。
    pub content: String,
    /// 摘录（Quote）所引用的来源卡 ID（若有）。
    pub quote_source: Option<super::CardId>,
}

/// 块类型。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BlockKind {
    /// 自己写的正文。
    #[default]
    Text,
    /// 摘录的原文（必须配 `quote_source` 回溯出处）。
    Quote,
    /// 用户标注 / 批注。
    Annotation,
}

impl Block {
    /// 构造正文块。
    pub fn text(content: impl Into<String>) -> Self {
        Block {
            kind: BlockKind::Text,
            content: content.into(),
            quote_source: None,
        }
    }

    /// 构造摘录块（带来源卡回溯）。
    pub fn quote(content: impl Into<String>, source: super::CardId) -> Self {
        Block {
            kind: BlockKind::Quote,
            content: content.into(),
            quote_source: Some(source),
        }
    }
}
