use super::{Block, CardId, CardKind, CardStatus, Link, Provenance};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// 系统中的唯一实体（PRD §3.1）。
///
/// **不含 position**：布局坐标属于 `ViewState`（布局状态），连接边属于知识状态
/// （[`Link`]）。两者分离是「位置 ≠ 关系」原则的代码化。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Card {
    /// 唯一坐标（PRD §3.1 解剖标记 #2）。
    pub id: CardId,
    /// 类型（解剖标记 #5）。
    pub kind: CardKind,
    /// 状态细标记（解剖标记 #4）。
    pub status: CardStatus,
    /// 标题 = 一个想法（解剖标记 #3，一卡一念）。
    pub title: String,
    /// 自由标签（抗预分类：结构由标签 + 连接涌现，而非文件夹）。
    #[serde(default)]
    pub tags: Vec<String>,
    /// 正文块序列（解剖标记 #7）。
    pub blocks: Vec<Block>,
    /// 出边集合（解剖标记 #6）。
    pub links: Vec<Link>,
    /// 来源（解剖标记 #8）。
    pub provenance: Provenance,
    /// 创建时间。
    pub created: DateTime<Utc>,
    /// 更新时间。
    pub updated: DateTime<Utc>,
}

impl Card {
    /// 构造一张卡。时间字段默认取 `now`。
    pub fn new(
        id: CardId,
        kind: CardKind,
        title: impl Into<String>,
        provenance: Provenance,
        now: DateTime<Utc>,
    ) -> Self {
        Card {
            id,
            kind,
            status: CardStatus::default(),
            title: title.into(),
            tags: Vec::new(),
            blocks: Vec::new(),
            links: Vec::new(),
            provenance,
            created: now,
            updated: now,
        }
    }

    /// 便捷构造：捕获态临时卡（菩提晋升）。
    pub fn fleeting(id: CardId, title: impl Into<String>, provenance: Provenance, now: DateTime<Utc>) -> Self {
        Self::new(id, CardKind::Fleeting, title, provenance, now)
    }

    /// 添加一条带语义的关系边（Connect 算子的数据态）。
    ///
    /// `updated` 由调用方维护，此处只记录连接。
    pub fn link_to(&mut self, to: CardId, rel: super::RelationKind, why: Option<String>) {
        self.links.push(Link { to, rel, why });
    }

    /// 该卡是否落库（界面卡不落库）。
    pub fn is_stored(&self) -> bool {
        self.kind.is_stored()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Operator, RelationKind};
    use crate::id::NoteId;

    fn sample_id() -> CardId {
        NoteId::Timestamp("20261017000000".to_string())
    }

    #[test]
    fn builds_fleeting_card() {
        let now = Utc::now();
        let card = Card::fleeting(sample_id(), "读到的想法", Provenance::manual(now), now);
        assert_eq!(card.kind, CardKind::Fleeting);
        assert!(card.is_stored());
        assert_eq!(card.status, CardStatus::Inbox);
    }

    #[test]
    fn interface_card_is_not_stored() {
        let now = Utc::now();
        let mut card = Card::new(sample_id(), CardKind::Interface, "筛选器", Provenance::manual(now), now);
        assert!(!card.is_stored());
        card.link_to(sample_id(), RelationKind::Support, Some("示例".into()));
        assert_eq!(card.links.len(), 1);
    }

    #[test]
    fn serde_roundtrip() {
        let now = Utc::now();
        let mut card = Card::fleeting(sample_id(), "想法", Provenance::manual(now), now);
        card.link_to(sample_id(), RelationKind::Extend, None);
        card.blocks.push(Block::text("用自己的话重述"));
        let json = serde_json::to_string(&card).expect("serialize");
        let back: Card = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(card, back);
    }

    #[test]
    fn eight_operators() {
        assert_eq!(Operator::all().len(), 8);
    }
}
