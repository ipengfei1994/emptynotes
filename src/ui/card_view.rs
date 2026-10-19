//! 通用卡片组件 `CardView` 与左栏列表行 `CardRow`（PRD §3.1 解剖 8 标记 + §3.4 界面连续统）。
//!
//! 设计原则：
//! - **外壳 + 内容插槽组合**，不做 switch 上帝组件。`Card` 自带 `blocks`（解剖标记 #7），
//!   正文区即内容插槽；连接点（#6）、来源（#8）、状态（#4）、类型（#5）、ID（#2）是外壳的固定槽位。
//! - **同一组件两种密度**：`CardView::full` 是 L3 展开态（中栏阅读）；`CardRow` 是 Compress
//!   列表行（左栏），二者共用 `Card` 与同一套状态/类型/连接渲染函数，保证视觉语言不分叉。
//! - **主题跟随**：浅色=纸白墨、深色=深墨米白；朱砂仅用于状态点与连线，不做装饰（与 PRD §6 一致）。
//! - **类型安全**：用 `#[derive(IntoElement)]` + `impl RenderOnce`，`cx.theme()` 在 `render` 内取色，
//!   与 gpui-kit 现有组件（Badge/Tag）同构。

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Div, ElementId, FontWeight, Hsla, IntoElement, InteractiveElement,
    RenderOnce, Stateful, StatefulInteractiveElement, Window,
};
use gpui_kit::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::Collapsible;
use gpui_kit::component::tag::{Tag, TagVariant};
use gpui_kit::component::theme::Theme;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex, Icon};
use gpui_kit::component::badge::Badge;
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
    /// 以一张卡构建全幅视图（中栏阅读 / Expand 算子的产物）。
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

/// 左栏列表行（Compress 态）。实现 `SidebarItem`，可直接塞进 `SidebarGroup`。
///
/// 与 `CardView` 共享 `kind_icon` / `status_color` / `short_id`，保证列表行与全幅卡
/// 的视觉语言同源——这正是「一切皆是卡片」在界面层的体现。
#[derive(Clone)]
pub struct CardRow {
    card: Option<Card>,
    hint: Option<String>,
    selected: bool,
    on_click: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    collapsed: bool,
}

impl CardRow {
    /// 由一张卡构建可点击的列表行。
    pub fn from_card(
        card: Card,
        selected: bool,
        on_click: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    ) -> Self {
        Self {
            card: Some(card),
            hint: None,
            selected,
            on_click,
            collapsed: false,
        }
    }

    /// 空状态提示行（不可点击）。
    pub fn hint(text: &str) -> Self {
        Self {
            card: None,
            hint: Some(text.to_string()),
            selected: false,
            on_click: Rc::new(|_, _, _| {}),
            collapsed: false,
        }
    }

    /// 渲染为单一具体类型 `Stateful<Div>`（`.id()` 把 `Div` 包成 `Stateful<Div>`），
    /// 供 `RailEntry` 在 `match` 两个分支时统一返回类型。
    pub fn element(self, id: ElementId, theme: &Theme) -> Stateful<Div> {
        card_row_div(self.card, self.hint, self.selected, self.on_click, id, theme)
    }
}

/// 列表行实际布局。抽出为自由函数，使 `RenderOnce`（无 id）与 `SidebarItem`（带 id）共用同一套渲染，
/// 避免两份视觉分叉——这是「界面无 chrome 残留」在工程上的直接要求。
fn card_row_div(
    card: Option<Card>,
    hint: Option<String>,
    selected: bool,
    on_click: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    id: ElementId,
    theme: &Theme,
) -> Stateful<Div> {
    // 先 `.id()` 把 Div 包成 Stateful<Div>：`on_click` 仅定义在 StatefulInteractiveElement 上，
    // 而 Div 只实现 InteractiveElement、未实现 StatefulInteractiveElement（gpui 0.2.2 的设计）。
    // 这与 gpui-kit 自带组件（如 Button）的 `.id("label").on_click(...)` 写法一致。
    let base = div().id(id).w_full().px_2().py(px(5.));

    if let Some(text) = hint {
        return base.text_color(theme.muted_foreground).child(text);
    }

    let card = card.expect("CardRow::hint 已特判");
    let dot = status_color(card.status, theme);

    // 用 Div 固有 `on_click(&mut self)`（而非 StatefulInteractiveElement 的链式 `on_click(self)`），
    // 绑定到 `let mut` 上，规避右值上 `&mut self` 与链式 `self` 的方法解析歧义。
    base.rounded(px(4.))
        .when(selected, |this| this.bg(theme.sidebar_accent))
        .when(!selected, |this| {
            this.hover(|this| this.bg(theme.sidebar_accent.opacity(0.45)))
        })
        .on_click(move |ev, window, cx| on_click(ev, window, cx))
        .child(
            h_flex()
                .w_full()
                .items_start()
                .gap_x_2()
                .child(kind_icon(&card.kind, selected, theme).mt(px(1.)))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w(px(0.))
                        .gap(px(1.))
                        .child(
                            div()
                                .text_sm()
                                .when(selected, |this| this.font_weight(FontWeight::MEDIUM))
                                .truncate()
                                .child(card.title.clone()),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .truncate()
                                .child(format!(
                                    "{} · {}",
                                    card.provenance.source_kind.label(),
                                    short_id(&card.id)
                                )),
                        ),
                )
                .when(!card.links.is_empty(), |this| {
                    this.child(Badge::new().count(card.links.len()))
                })
                .child(div().size(px(7.)).rounded_full().bg(dot).mt(px(5.))),
        )
}

impl Collapsible for CardRow {
    fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    fn is_collapsed(&self) -> bool {
        self.collapsed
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

/// 解剖标记 #2：唯一坐标 ID 的短形式（取尾部 4 位，列表与卡片共用）。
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
