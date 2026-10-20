//! 通用卡片组件 `CardView`（PRD §3.1 解剖 8 标记 + §3.4 界面连续统）。
//!
//! 设计原则：
//! - **外壳 + 内容插槽组合**，不做 switch 上帝组件。`Card` 自带 `blocks`（解剖标记 #7），
//!   正文区即内容插槽；连接点（#6）、来源（#8）、状态（#4）、类型（#5）、ID（#2）是外壳的固定槽位。
//! - **L3 展开态专用**：三栏时代的左栏列表行（Compress 态）已随货架一并删除——
//!   「一切皆是卡片」不再用列表罗列卡片，开机即一张卡的全幅展开。
//! - **顺链摸瓜**：连接点（#6）的关系芯片可点，点哪张跳哪张；回链（入站连接）同权。
//!   链接强度序第一条（直链）在界面上就是这么落的。
//! - **主题跟随**：浅色=纸白墨、深色=深墨米白；朱砂仅用于状态点与引线，不做装饰（与 PRD §6 一致）。
//! - **类型安全**：用 `#[derive(IntoElement)]` + `impl RenderOnce`，`cx.theme()` 在 `render` 内取色，
//!   与 gpui-kit 现有组件（Badge/Tag）同构。

use std::rc::Rc;

use gpui::{
    App, Div, FontWeight, Hsla, IntoElement, RenderOnce, Stateful, StatefulInteractiveElement,
    Window,
};
use gpui_kit::*;
use gpui_kit::assets::IconName;
use gpui_kit::component::tag::{Tag, TagVariant};
use gpui_kit::component::theme::Theme;
use gpui_kit::component::{ActiveTheme, h_flex, v_flex, Icon};
use gpui_kit::prelude::FluentBuilder;

use crate::card::{
    Block, BlockKind, Card, CardId, CardKind, CardStatus, Link, Provenance, RelationKind,
    SourceKind,
};

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源）。界面控制区保持系统无衬线。
const READING_FONT: &str = "Noto Serif SC";
/// 元信息等宽字体：ID / 日期 / 计数——索引卡打字机质感（v3 品味动作②）。
const MONO_FONT: &str = "Consolas";

/// 一条入站连接（回链）：哪张卡指向本卡、什么关系、为什么。
#[derive(Clone)]
pub struct InLink {
    /// 指向本卡的那张卡。
    pub from: CardId,
    /// 来源卡标题（芯片上截断显示）。
    pub from_title: String,
    /// 关系语义。
    pub rel: RelationKind,
}

/// 点按关系芯片的回调：跳到目标卡（顺链摸瓜）。
pub type OnJump = Rc<dyn Fn(&CardId, &mut Window, &mut App)>;

/// 全幅卡片（L3 展开态）。`Card` 的所有解剖标记在此显式落位。
#[derive(Clone, IntoElement)]
pub struct CardView {
    card: Card,
    /// 回链：别人的卡指向本卡的关系（入站连接）。
    inlinks: Vec<InLink>,
    /// 点按关系芯片跳转目标卡；`None` 时芯片只读。
    on_jump: Option<OnJump>,
}

impl CardView {
    /// 以一张卡构建全幅视图（Expand 算子的产物 = 一张卡即界面时的卡身）。
    pub fn full(card: Card, inlinks: Vec<InLink>, on_jump: Option<OnJump>) -> Self {
        Self {
            card,
            inlinks,
            on_jump,
        }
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
            .bg(theme.popover) // 纸面：三表面里最亮的一层（纸=popover/壳=background/桌=深一档）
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
                            .font_family(MONO_FONT)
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
            // ── 连接点（#6）：出边（本卡 → 他卡），芯片可点，顺链摸瓜
            .when(!card.links.is_empty(), |this| {
                this.child(render_links(&card.links, &self.on_jump, theme))
            })
            // ── 回链：入边（他卡 → 本卡），同样可点
            .when(!self.inlinks.is_empty(), |this| {
                this.child(render_inlinks(&self.inlinks, &self.on_jump, theme))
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

/// 关系芯片：描边 chip（非灰底 pill），可点时手型光标 + 悬停描边变链接色。
/// `bind` 已把目标 ID 与回调闭包系好——这里只决定「装不装 on_click」。
fn relation_chip(
    id: String,
    text: String,
    theme: &Theme,
    bind: Option<(CardId, OnJump)>,
) -> Stateful<Div> {
    let chip = div()
        .id(id)
        .px_2()
        .py(px(3.))
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border)
        .text_xs()
        .child(text);
    match bind {
        Some((to, cb)) => chip
            .cursor(CursorStyle::PointingHand)
            .hover(|this| this.border_color(theme.link).text_color(theme.link))
            .on_click(move |_, window, cx| cb(&to, window, cx)),
        None => chip.text_color(theme.muted_foreground),
    }
}

/// 解剖标记 #6：连接点（出边）。每条边 = 关系语义 + 目标卡短 ID；可点即跳。
fn render_links(
    links: &[Link],
    on_jump: &Option<OnJump>,
    theme: &Theme,
) -> Div {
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
                .children(links.iter().enumerate().map(|(i, l)| {
                    relation_chip(
                        // 带下标保 id 唯一：同一目标卡可以有多条不同语义的边
                        format!("link-chip-{}-{}", i, short_id(&l.to)),
                        format!("{} → {}", l.rel.label(), short_id(&l.to)),
                        theme,
                        on_jump.as_ref().map(|cb| (l.to.clone(), cb.clone())),
                    )
                })),
        )
}

/// 回链（入边）：他卡 → 本卡。方向用「←」，标题截断防芯片过宽。
fn render_inlinks(
    inlinks: &[InLink],
    on_jump: &Option<OnJump>,
    theme: &Theme,
) -> Div {
    v_flex()
        .gap_2()
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("回链 {} 条", inlinks.len())),
        )
        .child(
            h_flex()
                .flex_wrap()
                .gap_1()
                .children(inlinks.iter().enumerate().map(|(i, l)| {
                    relation_chip(
                        format!("inlink-chip-{}-{}", i, short_id(&l.from)),
                        format!("← {} · {}", l.rel.label(), truncate_chars(&l.from_title, 10)),
                        theme,
                        on_jump.as_ref().map(|cb| (l.from.clone(), cb.clone())),
                    )
                })),
        )
}

/// 按字符数截断（中文友好），超出补省略号。
fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let head: String = s.chars().take(max).collect();
        format!("{}…", head)
    }
}

/// 解剖标记 #8：来源 provenance。来源图标 + 来源类型/标题 + 捕获时间。
/// 整行等宽——索引卡打字机质感；日期是「当初为什么存它」的第一线索。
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
        SourceKind::Selection => IconName::MousePointer,
    };
    h_flex()
        .items_center()
        .gap_2()
        .min_w_0() // 行本身允许收缩（flex 列内 stretch 宽度受纸卡约束）
        .child(
            Icon::new(name)
                .size_5()
                .text_color(theme.muted_foreground),
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(theme.muted_foreground)
                // min_w_0 + flex_1 + truncate：长来源标题在卡内收成省略号，
                // 绝不把时间戳顶出纸卡右边（min-width:auto 是溢出元凶）。
                .min_w_0()
                .flex_1()
                .truncate()
                .child(format!("来源 · {} · {}", src, when)),
        )
}
