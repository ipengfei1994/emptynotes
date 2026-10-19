use serde::{Deserialize, Serialize};

/// 知识状态：卡片间的连接边（PRD §3.1 解剖标记 #6 + §5.8 关系语法）。
///
/// 与布局坐标（`ViewState`）互斥：位置是布局状态，连接是知识状态。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Link {
    /// 目标卡 ID。
    pub to: super::CardId,
    /// 关系语义类型。
    pub rel: RelationKind,
    /// 「为什么连接」：一句话理由。MVP 可空，但入口常驻（F3 拦截裸链）。
    pub why: Option<String>,
}

/// 关系类型（PRD §5.8）。
///
/// MVP 先行三种（支持 / 反驳 / 延伸）；预留三种（依赖 / 例证 / 相关）在后续枚举扩充。
/// **本枚举与 [`Operator`](super::Operator) 同为封闭集合，扩充需走 PRD §3.2 提案，不得擅自加值。**
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RelationKind {
    /// 此卡佐证彼卡。
    #[default]
    Support,
    /// 此卡反对彼卡。
    Refute,
    /// 此卡展开彼卡。
    Extend,
}

impl RelationKind {
    /// 中文标签。
    pub fn label(&self) -> &'static str {
        match self {
            RelationKind::Support => "支持",
            RelationKind::Refute => "反驳",
            RelationKind::Extend => "延伸",
        }
    }
}
