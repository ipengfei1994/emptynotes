//! 卡片本体论（系统论层根模型）。
//!
//! 本模块是「一切皆是卡片」宪法的实现核心（PRD §3.1–3.2）。[`Card`] 是系统中
//! 唯一实体；界面里看到的一切——笔记、筛选器、图标、整个窗口——都是一张卡
//! 或一组卡经算子（[`Operator`]，PRD §3.2）变换后的视图。
//!
//! 设计边界（PRD §3.1）：
//! - **分型**：[`CardKind`] 分知识卡（Fleeting/Permanent/Structure/Source）与界面卡（Interface）。
//! - **分寿命**：界面卡只进 `ViewState`，**不落库**；本模块只定义领域模型，不负责存储。
//! - **位置 ≠ 关系**：布局坐标是 `ViewState`（布局状态），连接边是知识状态（`links`）。
//!
//! 迁移状态（PRD §7.0，第二步已执行）：旧 `models` 模块（Material / Zettel / Link /
//! Reference）已整体删除，`Card` 成为全仓库唯一根模型——GUI、CLI、存储层均直接消费
//! `Card`。`SourceKind` 已从旧 `models::material` 上提为本模块的 [`SourceKind`]；
//! `MaterialState` 由 [`CardStatus`] 取代，`models::link::Link` / `models::zettel::Zettel`
//! 收敛进 [`Card::links`] 与 `CardKind::Permanent`。

pub mod assembly;
pub mod block;
pub mod card;
pub mod kind;
pub mod link;
pub mod operator;
pub mod provenance;
pub mod source_kind;
pub mod status;

pub use assembly::{Assembly, AssemblyKind};
pub use block::{Block, BlockKind};
pub use card::Card;
pub use kind::CardKind;
pub use link::{Link, RelationKind};
pub use operator::Operator;
pub use provenance::Provenance;
pub use source_kind::SourceKind;
pub use status::CardStatus;

/// 卡片唯一坐标。复用仓库既有 [`crate::id::NoteId`](crate::id::NoteId)（Timestamp/Uuid/Luhmann 三形态），
/// 避免引入第二套 ID 系统；满足「ID 即坐标」（P13）。
pub type CardId = crate::id::NoteId;
