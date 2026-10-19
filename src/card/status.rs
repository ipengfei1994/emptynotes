use serde::{Deserialize, Serialize};

/// 卡片状态细标记（PRD §3.1 解剖标记 #4）。
///
/// 只改细标记，不改卡片身份 / 内容。取代旧 `models::material::MaterialState`
/// （取值一一对齐，旧模块已删除）。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardStatus {
    /// 收集但未处理（收件箱）。
    #[default]
    Inbox,
    /// 整理中：正在拆分为原子笔记、加注。
    Organizing,
    /// 已连接：已用带语义的关系织入网络。
    Linked,
    /// 已归档：已折入结构卡，视为完成。
    Archived,
}

impl CardStatus {
    /// 中文标签（左栏状态筛选使用）。
    pub fn label(&self) -> &'static str {
        match self {
            CardStatus::Inbox => "临时",
            CardStatus::Organizing => "整理中",
            CardStatus::Linked => "已连接",
            CardStatus::Archived => "已归档",
        }
    }

    /// 全部状态，按显示顺序（渲染筛选 rail）。
    pub fn all() -> &'static [CardStatus] {
        &[
            CardStatus::Inbox,
            CardStatus::Organizing,
            CardStatus::Linked,
            CardStatus::Archived,
        ]
    }
}
