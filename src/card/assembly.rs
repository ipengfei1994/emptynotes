//! Assembly 组合结构（PRD §3.2 Aggregate 算子的数据态 + 乐高式构件体系）。
//!
//! **Assembly = 由多个构件组合形成的更高层次对象**：研究问题的卡片集合、
//! 主题知识结构、文章。与 [`Card`](super::Card) 的关系只有一条铁律：
//!
//! > **Assembly 不拥有卡片，只引用卡片。**
//!
//! 工作区不拥有卡片，文章也不拥有卡片——它们只组织和引用卡片。同一批乐高
//! 搭出一辆车和一座房子，不需要复制两套积木；卡片退出某个组合，内容与
//! 关系不受任何影响（可逆性）。
//!
//! 因此 `card_ids` 是 `CardId` 的引用列表，不是嵌套的 `Card`；删除组合
//! 绝不级联删除卡片。

use super::CardId;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Assembly 数据态：卡片的引用集合 + 命名 + 来源问题。
///
/// 与 `Card` 平级，但**不是**知识实体——它是「组织方式」，可随时拆开重组。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Assembly {
    /// 唯一坐标（复用 NoteId，ID 即坐标）。
    pub id: CardId,
    /// 组合类型：工作区 / 文章。
    pub kind: AssemblyKind,
    /// 组合的名字（用户可改）。
    pub name: String,
    /// 工作区的核心：围绕哪一个问题。文章为 `None`。
    #[serde(default)]
    pub question: Option<String>,
    /// 被引用的卡片 ID 序列（有序，即排列顺序）。
    pub card_ids: Vec<CardId>,
    /// 创建时间。
    pub created: DateTime<Utc>,
    /// 更新时间。
    pub updated: DateTime<Utc>,
}

/// Assembly 类型（封闭小集合，MVP 两种）。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssemblyKind {
    /// 工作区：围绕一个问题保存的布局 + 卡片集合 + 筛选条件。
    Workspace,
    /// 文章：卡片引用 + 章节结构 + 原创正文构成的复合对象（章节结构后续迭代）。
    Article,
}

impl AssemblyKind {
    /// 中文标签。
    pub fn label(&self) -> &'static str {
        match self {
            AssemblyKind::Workspace => "工作区",
            AssemblyKind::Article => "文章",
        }
    }
}

impl Assembly {
    /// 构造一个空组合。时间字段默认取 `now`。
    pub fn new(
        id: CardId,
        kind: AssemblyKind,
        name: impl Into<String>,
        question: Option<String>,
        now: DateTime<Utc>,
    ) -> Self {
        Assembly {
            id,
            kind,
            name: name.into(),
            question,
            card_ids: Vec::new(),
            created: now,
            updated: now,
        }
    }

    /// 便捷构造：工作区（围绕一个问题）。
    pub fn workspace(id: CardId, name: impl Into<String>, question: Option<String>, now: DateTime<Utc>) -> Self {
        Self::new(id, AssemblyKind::Workspace, name, question, now)
    }

    /// 便捷构造：文章。
    pub fn article(id: CardId, name: impl Into<String>, now: DateTime<Utc>) -> Self {
        Self::new(id, AssemblyKind::Article, name, None, now)
    }

    /// 把一张卡加入组合（Aggregate / Reference 算子的数据态）。
    ///
    /// 幂等：重复加入不产生第二条引用。返回是否真正发生了加入。
    pub fn add_card(&mut self, id: CardId, now: DateTime<Utc>) -> bool {
        if self.card_ids.iter().any(|c| c == &id) {
            return false;
        }
        self.card_ids.push(id);
        self.updated = now;
        true
    }

    /// 把一张卡移出组合（可逆性：拆开不破坏卡片本身）。
    pub fn remove_card(&mut self, id: &CardId, now: DateTime<Utc>) -> bool {
        let before = self.card_ids.len();
        self.card_ids.retain(|c| c != id);
        if self.card_ids.len() != before {
            self.updated = now;
            true
        } else {
            false
        }
    }

    /// 组合是否已引用该卡。
    pub fn contains(&self, id: &CardId) -> bool {
        self.card_ids.iter().any(|c| c == id)
    }

    /// 组合内卡片数。
    pub fn len(&self) -> usize {
        self.card_ids.len()
    }

    /// 组合是否为空。
    pub fn is_empty(&self) -> bool {
        self.card_ids.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::NoteId;

    fn id(s: &str) -> CardId {
        NoteId::Timestamp(s.into())
    }

    fn now() -> DateTime<Utc> {
        DateTime::parse_from_rfc3339("2026-10-18T10:00:00Z")
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn assembly_constructs_empty() {
        let a = Assembly::workspace(id("asm-1"), "理解如何发生", Some("理解是如何发生的？".into()), now());
        assert_eq!(a.kind, AssemblyKind::Workspace);
        assert_eq!(a.name, "理解如何发生");
        assert_eq!(a.question.as_deref(), Some("理解是如何发生的？"));
        assert!(a.is_empty());
        assert_eq!(a.len(), 0);
    }

    #[test]
    fn add_card_is_idempotent() {
        let mut a = Assembly::article(id("asm-1"), "论深度阅读", now());
        assert!(a.add_card(id("c1"), now()));
        assert!(!a.add_card(id("c1"), now())); // 重复加入不产生第二条引用
        assert_eq!(a.len(), 1);
        assert!(a.contains(&id("c1")));
    }

    #[test]
    fn remove_card_keeps_card_itself() {
        let mut a = Assembly::workspace(id("asm-1"), "主题", None, now());
        a.add_card(id("c1"), now());
        assert!(a.remove_card(&id("c1"), now()));
        assert!(!a.remove_card(&id("c1"), now())); // 已不在组合里
        assert!(a.is_empty());
        // 注意：移出组合只动引用列表，卡片本体不在此模块职责内——由调用方保证。
    }

    #[test]
    fn serde_roundtrip() {
        let mut a = Assembly::workspace(id("asm-1"), "理解如何发生", Some("理解？".into()), now());
        a.add_card(id("c1"), now());
        a.add_card(id("c2"), now());
        let json = serde_json::to_string(&a).unwrap();
        let back: Assembly = serde_json::from_str(&json).unwrap();
        assert_eq!(a, back);
        assert_eq!(back.len(), 2);
    }

    #[test]
    fn question_defaults_to_none() {
        // 旧数据无 question 字段时应能反序列化（serde default）。
        let json = r#"{"id":{"Timestamp":"asm-9"},"kind":"Article","name":"旧文章","card_ids":[],"created":"2026-10-18T10:00:00Z","updated":"2026-10-18T10:00:00Z"}"#;
        let a: Assembly = serde_json::from_str(json).unwrap();
        assert_eq!(a.question, None);
        assert_eq!(a.kind, AssemblyKind::Article);
    }
}
