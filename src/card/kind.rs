use serde::{Deserialize, Serialize};

/// 卡片类型（PRD §3.1 解剖标记 #5）。
///
/// 分型边界：知识卡（Fleeting/Permanent/Structure/Source）是知识、落库；
/// 界面卡（Interface）是工具、只进 `ViewState`（尚在规划中，**不污染知识库与检索**）。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CardKind {
    /// 捕获态临时卡：呼吸线上沉淀的菩提，朱砂轻标记，待处理。
    #[default]
    Fleeting,
    /// 永久卡：用自己的话写下的一个知识构件。
    Permanent,
    /// 结构卡：关于卡片的卡片——目录、提纲、工作区、文章骨架。
    Structure,
    /// 出处卡：原文与引文；赭石 + 沙底；永不修改只引用。
    Source,
    /// 界面卡：算子面板、筛选器、搜索、提示。工具也是卡（递归闭合，界面无 chrome 残留）。
    /// **不落库**。
    Interface,
}

impl CardKind {
    /// 中文标签（左栏 / 类型 chips 使用）。
    pub fn label(&self) -> &'static str {
        match self {
            CardKind::Fleeting => "临时",
            CardKind::Permanent => "永久",
            CardKind::Structure => "结构",
            CardKind::Source => "出处",
            CardKind::Interface => "界面",
        }
    }

    /// 该类型是否落库（知识卡 true，界面卡 false）。
    pub fn is_stored(&self) -> bool {
        !matches!(self, CardKind::Interface)
    }
}
