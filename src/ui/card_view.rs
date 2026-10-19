//! 通用卡片组件 `CardView`（PRD §3.1 解剖 8 标记 + §3.4 界面连续统）。
//!
//! 设计原则：
//! - **外壳 + 内容插槽组合**，不做 switch 上帝组件。`Card` 自带 `blocks`（解剖标记 #7），
//!   正文区即内容插槽；连接点（#6）、来源（#8）、状态（#4）、类型（#5）、ID（#2）是外壳的固定槽位。
//! - **L3 展开态专用**：三栏时代的左栏列表行（Compress 态）已随货架一并删除——
//!   「一切皆是卡片」不再用列表罗列卡片，开机即一张卡的全幅展开。
//! - **主题跟随**：浅色=纸白墨、深色=深墨米白；朱砂仅用于状态点与引线，不做装饰（与 PRD §6 一致）。
//! - **类型安全**：用 `#[derive(IntoElement)]` + `impl RenderOnce`，`cx.theme()` 在 `render` 内取色，
//!   与 gpui-kit 现有组件（Badge/Tag）同构。

use gpui::{
    App, Div, FontWeight, Hsla, IntoElement, RenderOnce, Window,
};
use gpui_kit::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::tag::{Tag, TagVariant};
use gpui_kit::component::theme::Theme;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex, Icon};
use gpui_kit::prelude::FluentBuilder;

use crate::card::{Block, BlockKind, Card, CardId, CardKind, CardStatus, Link, Provenance, SourceKind};

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源）。界面控制区保持系统无衬线。
const READING_FONT: &str = "Noto Serif SC";

/// 全幅卡片（L3 展开态）。`Card` 的所有解剖标记在此显式落位。
#[derive(Clone, IntoElement)]
pub struct CardView {
    card: Card,
}

impl CardView {
    /// 以一张卡构建全幅视图（Expand 算子的产物 = 一张卡即界面时的卡身）。
    pub fn full(card: Card) -> Self {
        Self { card }
    }
}

impl RenderOnce for CardView {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let card = &self.card;
        let ink = theme.danger; // 朱砂：状态点 / 引线 / 链接
        let dot = status_color(card.status, theme);

        v_flex()
            .w_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .gap(px(14.))
            // ── 顶栏：类型标记 + 状态点 + 状态标签 + 唯一坐标 ID（#5 #4 #2）
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        h_flex()
                            .items_center()
                            .gap_2()
                            .child(kind_icon(&card.kind, true, theme))
                            .child(
                                Tag::new()
                                    .with_variant(TagVariant::Secondary)
                                    .child(card.kind.label().to_string()),
                            )
                            .child(div().size(px(7.)).rounded_full().bg(dot))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(card.status.label().to_string()),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(short_id(&card.id)),
                    ),
            )
            // ── 标题 = 一个想法（#3）
            .child(
                div()
                    .font_family(READING_FONT)
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child(card.title.clone()),
            )
            // ── 正文块（#7）：内容插槽，按块类型分别渲染
            .children(card.blocks.iter().map(|b| render_block(b, theme, ink)))
            // ── 连接点（#6）：带语义的关系边，每条带「为什么连接」入口
            .when(!card.links.is_empty(), |this| {
                this.child(render_links(&card.links, theme))
            })
            // ── 来源（#8）：provenance，对抗收藏者谬误
            .child(render_provenance(&card.provenance, theme))
    }
}

// ──────────────────────────────────────────────────────────── 解剖标记渲染函数

/// 解剖标记 #4：状态点颜色。临时=朱砂（待处理提醒）、整理中=赭石、已连接=黛蓝、已归档=暖灰。
/// 状态变化只改细标记，不给整卡染色。
fn status_color(status: CardStatus, theme: &Theme) -> Hsla {
    match status {
        CardStatus::Inbox => theme.danger,
        CardStatus::Organizing => theme.warning,
        CardStatus::Linked => theme.info,
        CardStatus::Archived => theme.muted_foreground,
    }
}

/// 解剖标记 #5：类型图标（程序化派生，无图标库——Compress 极致态的视觉锚点）。
fn kind_icon(kind: &CardKind, active: bool, theme: &Theme) -> Icon {
    let name = match kind {
        CardKind::Fleeting => IconName::Sparkles,
        CardKind::Permanent => IconName::FilePen,
        CardKind::Structure => IconName::Layers,
        CardKind::Source => IconName::BookOpen,
        CardKind::Interface => IconName::List,
    };
    Icon::new(name).size_5().text_color(if active {
        theme.foreground
    } else {
        theme.muted_foreground
    })
}

/// 解剖标记 #2：唯一坐标 ID 的短形式（取尾部 4 位）。
fn short_id(id: &CardId) -> String {
    let s = id.to_string();
    let tail = &s[s.len().saturating_sub(4)..];
    format!("#{}", tail)
}

/// 解剖标记 #7：单个正文块。Text=衬线正文；Quote=朱砂引线摘录；Annotation=灰色批注。
fn render_block(block: &Block, theme: &Theme, ink: Hsla) -> Div {
    match block.kind {
        BlockKind::Text => div()
            .font_family(READING_FONT)
            .text_lg()
            .line_height(rems(1.75))
            .child(block.content.clone()),
        BlockKind::Quote => div()
            .border_l_2()
            .border_color(ink)
            .pl_3()
            .font_family(READING_FONT)
            .text_sm()
            .italic()
            .line_height(rems(1.6))
            .text_color(theme.muted_foreground)
            .child(block.content.clone()),
        BlockKind::Annotation => div()
            .text_sm()
            .text_color(theme.muted_foreground)
            .child(format!("注：{}", block.content)),
    }
}

/// 解剖标记 #6：连接点。每条边显示关系语义 + 目标卡短 ID；「为什么连接」入口常驻。
fn render_links(links: &[Link], theme: &Theme) -> Div {
    v_flex()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("连接 {} 条", links.len())),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(links.iter().map(|l| {
                    Tag::new()
                        .with_variant(TagVariant::Secondary)
                        .child(format!("{} → {}", l.rel.label(), short_id(&l.to)))
                })),
        )
}

/// 解剖标记 #8：来源 provenance。来源图标 + 来源类型/标题 + 捕获时间。
fn render_provenance(p: &Provenance, theme: &Theme) -> Div {
    let when = p.captured_at.format("%Y-%m-%d %H:%M").to_string();
    let src = match &p.title {
        Some(t) => format!("{} · {}", p.source_kind.label(), t),
        None => p.source_kind.label().to_string(),
    };
    let name = match p.source_kind {
        SourceKind::Manual => IconName::FilePen,
        SourceKind::WebClip => IconName::Globe,
        SourceKind::VoiceTranscript => IconName::Mic,
        SourceKind::ImageOcr => IconName::Scan,
        SourceKind::PdfAnnotation => IconName::BookOpen,
    };
    h_flex()
        .items_center()
        .gap_2()
        .child(
            Icon::new(name)
                .size_5()
                .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("来源 · {} · {}", src, when)),
        )
}
