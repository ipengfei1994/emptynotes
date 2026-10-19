//! 算子模型（PRD §3.2，架构宪法）。
//!
//! **算子（operator）= 作用于卡片的变换，是系统的「动词」。** 名词只有一种
//! （[`Card`](super::Card)），动词只有八个，锁死不加第九个。任何新功能必须先表述为
//! 算子组合，造不出来就不做。
//!
//! 三个性质：封闭集合 / 类型签名 / 可组合。**功能 = 算子组合的命名；布局 =
//! 算子组合 × 空间参数。**
//!
//! 首批落地三个数据态算子（Phase D，拖拽意图分派）：Connect / Aggregate /
//! Reference。三者正是「组合动作」的三种意图——建立关系 / 组成结构 / 加入文章。
//! 其余算子的 apply 随后续 Phase 落地。

/// 系统动词。封闭集合，共 8 个，锁死不加第 9 个（P12）。
///
/// 签名（输入 → 输出 → 生成的功能）见各变体文档。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    /// Capture 孕育：原料 → Fleeting 卡。生成快速收集、呼吸细线、剪藏。
    Capture,
    /// Expand 展开：卡 → 全幅视图。生成阅读器、卡片详情、出处面板、L4 界面。
    Expand,
    /// Compress 压缩：卡 → chip / bead。生成列表行、引用 chip、标签、状态点、图标（L1 极致态）。
    Compress,
    /// Aggregate 聚合：卡集 → 集合卡。生成工作区、收件箱、筛选结果、文章提纲、L5 应用。
    Aggregate,
    /// Connect 连接：两卡 + 关系类型 → 边。生成关系图谱、关联推荐、反向链接。
    Connect,
    /// Reference 引用：卡 → 他卡正文嵌入。生成写作层、双向链接、更新差异提示。
    Reference,
    /// Transform 变换：改 kind / status。生成整理工作流、状态流水线。
    Transform,
    /// Project 投影：查询卡 → 结果卡集。生成搜索、筛选、保存的搜索。
    Project,
}

impl Operator {
    /// 算子微标签（UI 工具卡顶部，如 CAPTURE / PROJECT）。
    pub fn label(&self) -> &'static str {
        match self {
            Operator::Capture => "CAPTURE",
            Operator::Expand => "EXPAND",
            Operator::Compress => "COMPRESS",
            Operator::Aggregate => "AGGREGATE",
            Operator::Connect => "CONNECT",
            Operator::Reference => "REFERENCE",
            Operator::Transform => "TRANSFORM",
            Operator::Project => "PROJECT",
        }
    }

    /// 全部 8 个算子（渲染算子面板用）。
    pub fn all() -> &'static [Operator] {
        &[
            Operator::Capture,
            Operator::Expand,
            Operator::Compress,
            Operator::Aggregate,
            Operator::Connect,
            Operator::Reference,
            Operator::Transform,
            Operator::Project,
        ]
    }

    // ---- 数据态 apply（Phase D 首批）----
    //
    // 以下三个算子的「数据态」落地：只改知识状态（links / 组合引用），
    // 不碰布局（ViewState）。GUI 层的交互（拖拽、选择器、输入框）在
    // 调用方；这里保证变换本身可单测、可组合。

    /// Connect 数据态：在 `source` 上写一条到 `to` 的边（含语义与理由）。
    pub fn apply_connect(
        source: &mut super::Card,
        to: super::CardId,
        rel: super::RelationKind,
        why: Option<String>,
        now: chrono::DateTime<chrono::Utc>,
    ) {
        source.link_to(to, rel, why);
        source.updated = now;
    }

    /// Aggregate 数据态：把 `ids` 加入组合（引用，不拥有；幂等）。
    ///
    /// 卡片退出组合不动卡片本体——可逆性由调用方通过
    /// [`Assembly::remove_card`](super::Assembly::remove_card) 兑现。
    pub fn apply_aggregate(assembly: &mut super::Assembly, ids: &[super::CardId], now: chrono::DateTime<chrono::Utc>) {
        for id in ids {
            assembly.add_card(id.clone(), now);
        }
    }

    /// Reference 数据态：把 `id` 加入文章组合（引用，不复制）。
    ///
    /// 「永不复制只引用」：原卡是唯一原文，文章只持有一个坐标。
    pub fn apply_reference(assembly: &mut super::Assembly, id: super::CardId, now: chrono::DateTime<chrono::Utc>) {
        assembly.add_card(id, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Assembly, Card, CardKind, Provenance, RelationKind};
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
    fn operator_set_is_closed_at_eight() {
        assert_eq!(Operator::all().len(), 8);
    }

    #[test]
    fn apply_connect_writes_edge() {
        let mut source = Card::new(id("c1"), CardKind::Fleeting, "源", Provenance::manual(now()), now());
        Operator::apply_connect(&mut source, id("c2"), RelationKind::Support, Some("佐证".into()), now());
        assert_eq!(source.links.len(), 1);
        assert_eq!(source.links[0].to, id("c2"));
        assert_eq!(source.links[0].why.as_deref(), Some("佐证"));
        assert_eq!(source.updated, now());
    }

    #[test]
    fn apply_aggregate_references_without_owning() {
        let mut a = Assembly::workspace(id("asm-1"), "主题", None, now());
        Operator::apply_aggregate(&mut a, &[id("c1"), id("c2"), id("c1")], now());
        assert_eq!(a.len(), 2); // 幂等：重复引用不第二条
        assert!(a.contains(&id("c1")) && a.contains(&id("c2")));
    }

    #[test]
    fn apply_reference_adds_single_reference() {
        let mut a = Assembly::article(id("asm-1"), "文章", now());
        Operator::apply_reference(&mut a, id("c9"), now());
        assert_eq!(a.card_ids, vec![id("c9")]);
    }
}
