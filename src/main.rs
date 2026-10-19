//! 无相笔记 (EmptyNotes) — 主界面入口：一张卡即界面（2026-10-19 二次跃迁）。
//!
//! 设计系统（PRD §1.5 二次跃迁 + 桌面《UI 设计方案》）：
//! - 主题 `themes/emptynotes.json`：纸白 `#FAF9F6` / 墨 `#1C1B1A` /
//!   朱砂 `#B5443A` / 暖灰白 `#E8E4DC`；深色为深墨 `#16161A` + 米白。
//!   朱砂是稀缺的注意力资源——只用于待处理提醒、引线与链接，不做装饰。
//! - 排版：界面文字用系统无衬线；阅读区用衬线（Noto Serif SC，思源宋体同源），
//!   18px / 行高 1.75 / 行宽 ≤ 700px（约 38 个汉字）。
//! - **一张卡即界面**：没有货架、没有收件箱、没有右面板。开机即一张卡的全幅展开态；
//!   标题栏 = 卡头（品牌 + ID 面包屑 + 窗口控件），卡身 = 全幅卡片
//!   （`CardView::full`，解剖 8 标记），卡脚 = 前后张导航。
//!   收藏癖的结构性根因（货架 / CARDS·N / 待入库）随之移除。
//! - 导航 = 顺链摸瓜（卡身「连接」区）→ 前后张序列 →（F4）登记册 → 全文搜索。
//!
//! 组件来自 gpui-kit 0.7.3（StatusBar / Button / Tag）；卡身由 `ui::card_view::CardView` 渲染。

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use gpui_kit::*;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tag::{Tag, TagVariant};
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::component::{ActiveTheme, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::assets::{AllAssets, IconName};
use gpui::{
    Div, FontWeight, Hsla, InteractiveElement, MouseButton, MouseDownEvent, Stateful,
    TitlebarOptions, Window, App,
};

use chrono::{DateTime, Utc};

use emptynotes::card::{
    Block, Card, CardKind, CardStatus, Link, Provenance, RelationKind, SourceKind,
};
use emptynotes::id::NoteId;
use emptynotes::storage::json::cards::load_cards;
use emptynotes::ui::card_view::CardView;

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;

/// 工作区状态：被渲染、被交互的单一数据源（直接持有 `Card` 序列）。
///
/// 三栏时代的筛选 / 视图切换 / 拖拽连线 / 组合面板全部随左栏一并删除——
/// 那张卡的全幅展开态就是整个界面，状态只剩下「当前是哪张卡」。
struct AppState {
    /// 当前工作区里的全部卡片（按创建时间倒序，最新在前）。
    cards: Vec<Card>,
    /// 选中的卡片在 `cards` 中的下标；`None` 表示一张卡都还没有。
    selected: Option<usize>,
}

impl AppState {
    fn new(cards_path: &Path) -> Self {
        let mut cards = load_cards(cards_path);
        cards.extend(seed_cards());
        // 去重：同一 ID 只保留一张（磁盘优先，seed 次之）。防止「磁盘已存 + seed 又播种」
        // 导致同一张卡在列表里出现两次、计数与行数不一致。NoteId 只实现 PartialEq（无 Hash），
        // 故用 Vec::contains 线性查重（卡片量为数十，O(n²) 可忽略）。
        let mut seen: Vec<NoteId> = Vec::new();
        cards.retain(|c| {
            if seen.iter().any(|id| id == &c.id) {
                false
            } else {
                seen.push(c.id.clone());
                true
            }
        });
        // 新收集的排在前——开机即最新的一张卡。
        cards.sort_by(|a, b| b.created.cmp(&a.created));

        Self {
            cards,
            // 开机即一张卡：没有货架可挑，第一张就是最新收入的那张。
            selected: None,
        }
    }

    /// 当前卡片。选中下标越界时回退首张（卡片集合变化时防止空白）。
    fn current(&self) -> Option<&Card> {
        match self.selected {
            Some(i) => self.cards.get(i).or_else(|| self.cards.first()),
            None => self.cards.first(),
        }
    }

    /// 前后张导航（环形）：序列是兜底路径，主路径是卡身里的顺链摸瓜。
    fn step(&mut self, delta: isize) {
        let n = self.cards.len();
        if n == 0 {
            self.selected = None;
            return;
        }
        let next = match self.selected {
            Some(i) => (i as isize + delta).rem_euclid(n as isize) as usize,
            None => 0,
        };
        self.selected = Some(next);
    }

    /// 当前位置（第几张 / 共几张）——卡脚的面包屑，防迷路。
    fn position(&self) -> Option<(usize, usize)> {
        self.selected
            .and_then(|i| self.cards.get(i))
            .map(|_| (self.selected.unwrap() + 1, self.cards.len()))
    }
}

/// 把 "2026-10-14 09:12" 解析为 UTC 时间（播种数据用，保序）。
fn seed_time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_str(&format!("{} +0000", s), "%Y-%m-%d %H:%M %z")
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

/// 一批精心构造的演示卡片，用于展示出处 / 连接等文献管理特性。
///
/// 链接（解剖标记 #6）在此预先织入一张小型网络：阅读 ↔ 深度工作、随笔 → 阅读、
/// 口述 → 随笔——让卡身「连接」区在关系连线交互落地前就有真实内容可展示。
fn seed_cards() -> Vec<Card> {
    let mut cards = Vec::new();

    let mut reading = Card::new(
        NoteId::Timestamp("seed-reading".into()),
        CardKind::Source,
        "把阅读变成思考",
        Provenance {
            source_kind: SourceKind::WebClip,
            title: Some("zettelkasten.de · Overview".into()),
            url: Some("https://zettelkasten.de/overview/".into()),
            app: None,
            window: None,
            captured_at: seed_time("2026-10-14 09:12"),
        },
        seed_time("2026-10-14 09:12"),
    );
    reading.status = CardStatus::Organizing;
    reading.tags = vec!["阅读方法".into(), "Zettelkasten".into()];
    reading.blocks.push(Block::quote(
        "The Zettelkasten Method is a system for note-taking and knowledge management. It is not about collecting notes, but about developing ideas.",
        NoteId::Timestamp("seed-reading".into()),
    ));
    reading.blocks.push(Block::text(
        "阅读是输入，写作是输出；卡片盒让两者在同一条链路上发生。\n\n与其在书页边角写批注，不如把每一处有共鸣的句子拆成一张原子卡片，再为它写一句自己的话。当卡片足够多，连接自然涌现——这才是「理解」的可观测形态。\n\n方法上：先捕获（capture），再整理（organize），后连接（link），最后归档（archive）。",
    ));
    reading.links.push(Link {
        to: NoteId::Timestamp("seed-deepwork".into()),
        rel: RelationKind::Extend,
        why: Some("共同讨论「理解如何发生」".into()),
    });
    cards.push(reading);

    let mut deepwork = Card::new(
        NoteId::Timestamp("seed-deepwork".into()),
        CardKind::Source,
        "《深度工作》批注",
        Provenance {
            source_kind: SourceKind::PdfAnnotation,
            title: Some("Deep Work (PDF)".into()),
            url: None,
            app: None,
            window: None,
            captured_at: seed_time("2026-10-13 21:40"),
        },
        seed_time("2026-10-13 21:40"),
    );
    deepwork.status = CardStatus::Linked;
    deepwork.tags = vec!["专注".into(), "效率".into()];
    deepwork.blocks.push(Block::quote(
        "The key is to transform your mind to support the pursuit of regularly distributed concentration.",
        NoteId::Timestamp("seed-deepwork".into()),
    ));
    deepwork.blocks.push(Block::text(
        "注意力是稀缺资源，需要被当作资产来配置，而非被默认消耗。\n\n作者提出：高质量产出 = 时间 × 专注强度。把「是否进入深度状态」当作每日第一决策，比「做了多少事」更接近真实产出。",
    ));
    deepwork.links.push(Link {
        to: NoteId::Timestamp("seed-reading".into()),
        rel: RelationKind::Support,
        why: Some("深度工作支撑阅读方法".into()),
    });
    cards.push(deepwork);

    let mut voice = Card::new(
        NoteId::Timestamp("seed-voice".into()),
        CardKind::Source,
        "周三散步的口述",
        Provenance {
            source_kind: SourceKind::VoiceTranscript,
            title: None,
            url: None,
            app: None,
            window: None,
            captured_at: seed_time("2026-10-14 07:05"),
        },
        seed_time("2026-10-14 07:05"),
    );
    voice.status = CardStatus::Inbox;
    voice.tags = vec!["灵感".into()];
    voice.blocks.push(Block::text(
        "周三散步时想到：工具的克制，来自对「想做什么」的清醒。少一个按钮，多一分留白。\n\n无相笔记的核心诉求，是想收纳一切 raw 的收集——手写的、拍下来的、说出来的，先收进来，再慢慢长成网络。",
    ));
    voice.links.push(Link {
        to: NoteId::Timestamp("seed-essay".into()),
        rel: RelationKind::Support,
        why: Some("工具克制呼应产品哲学".into()),
    });
    cards.push(voice);

    let mut essay = Card::new(
        NoteId::Timestamp("seed-essay".into()),
        CardKind::Source,
        "少即是多的随笔",
        Provenance {
            source_kind: SourceKind::Manual,
            title: None,
            url: None,
            app: None,
            window: None,
            captured_at: seed_time("2026-10-10 18:22"),
        },
        seed_time("2026-10-10 18:22"),
    );
    essay.status = CardStatus::Archived;
    essay.tags = vec!["产品哲学".into()];
    essay.blocks.push(Block::text(
        "产品的品味，藏在它「拒绝做什么」里。无相笔记选择不成为又一个富文本编辑器，也不成为心理诊所——它只帮你把世界收集进来，再慢慢长成自己的网络。",
    ));
    essay.links.push(Link {
        to: NoteId::Timestamp("seed-reading".into()),
        rel: RelationKind::Extend,
        why: Some("同一产品哲学的不同表述".into()),
    });
    cards.push(essay);

    let mut ocr = Card::new(
        NoteId::Timestamp("seed-ocr".into()),
        CardKind::Source,
        "白板上的知识网络",
        Provenance {
            source_kind: SourceKind::ImageOcr,
            title: None,
            url: None,
            app: None,
            window: None,
            captured_at: seed_time("2026-10-14 10:31"),
        },
        seed_time("2026-10-14 10:31"),
    );
    ocr.status = CardStatus::Inbox;
    ocr.tags = vec!["架构".into()];
    ocr.blocks.push(Block::text(
        "白板上画了一张以「我」为中心的星型网络：阅读 → 卡片 → 连接 → 结构笔记。OCR 文本略杂乱，需在整理中阶段重排。",
    ));
    cards.push(ocr);

    cards
}

/// 根视图：一张卡即界面的持有者，订阅 `AppState` 以在状态变化时重渲染。
struct RootView {
    state: gpui::Entity<AppState>,
}

impl RootView {
    fn new(state: gpui::Entity<AppState>, cx: &mut gpui::Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

impl gpui::Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        let state = self.state.read(cx);
        let state_entity = self.state.clone();
        let theme = cx.theme();

        // 界面连续统 L4：整个窗口 = 一张卡的全幅展开态。
        // 窗口之外是「书桌」（中性底 theme.muted），窗口之内是一张带边框/圆角/投影的纸卡；
        // 标题栏 = 卡头，全幅卡片 = 卡身，导航栏 = 卡脚。
        // 没有货架、没有收件箱、没有右面板——收藏癖的结构性根因已移除。
        v_flex()
            .relative()
            .size_full()
            .bg(theme.muted) // 书桌：中性底，衬托纸卡
            .text_color(theme.foreground)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(2.)) // 书桌留白压到最窄：纸卡几乎贴满窗口，只留一圈极细描边感
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background) // 纸卡表面
                            .overflow_hidden()
                            .shadow_sm()
                            // 卡头：品牌 + ID 面包屑 + 窗口控件（也是拖拽区）
                            .child(render_title_bar(&state, cx))
                            // 卡身：一张卡的全幅展开态（L3 Expand）
                            .child(render_full_card(&state, cx))
                            // 卡脚：前后张导航 + 位置面包屑
                            .child(render_card_footer(&state, &state_entity, cx)),
                    ),
            )
    }
}

/// 卡身：一张卡的全幅展开态。滚动区内居中，行宽 ≤ 700px。
/// 一张卡都还没有时给空态提示（不摆货架）。
fn render_full_card(state: &AppState, cx: &App) -> Div {
    match state.current() {
        None => render_no_card(cx),
        Some(card) => {
            let card = card.clone();
            div()
                .flex_1()
                .min_h_0()
                .child(
                    div()
                        .size_full()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .px_6()
                                .py_6()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(READING_MEASURE))
                                        .gap(px(20.))
                                        // 解剖 8 标记全幅落位（类型/状态/ID/标题/正文/连接/来源）
                                        .child(CardView::full(card.clone()))
                                        // 待处理的念头：临时 / 整理中的卡，正文之后三问引导
                                        .when(
                                            matches!(
                                                card.status,
                                                CardStatus::Inbox | CardStatus::Organizing
                                            ),
                                            |this| this.child(render_pending_callout(&card, cx)),
                                        ),
                                ),
                        ),
                )
        }
    }
}

/// 空态：一张卡都还没有。只提示捕捉手势，不摆货架、不摆收件箱。
fn render_no_card(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(theme.foreground)
                .child("一张卡都还没有"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("在任意界面选中文字，⌥⇧C 即可收成一张卡"),
        )
}

/// 卡头（自定义标题栏，替代被 `appears_transparent` 隐藏的系统标题栏）：
/// - 左侧品牌区可拖拽移动窗口（`start_window_move`）；
/// - 品牌之后是 ID 面包屑：你在哪张卡的展开态（防迷路）；
/// - 右侧手绘最小化 / 最大化 / 关闭按钮（原生控件已不存在）。
/// 朱砂只留给「关闭」的悬停态，作为唯一的危险操作提示。
fn render_title_bar(state: &AppState, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let crumb = match state.current() {
        Some(c) => format!("{} · {}", short_id(&c.id), c.title),
        None => "空".to_string(),
    };
    h_flex()
        .id("app-titlebar")
        .h(px(38.))
        .w_full()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .px_3()
        .bg(theme.background)
        .border_b_1()
        .border_color(theme.border)
        // 左侧品牌区（含弹性空白）整体作为拖拽区：按下左键即发起窗口移动。
        // 与右侧控制区分离，避免点击按钮时误触发窗口拖动。
        .child(
            h_flex()
                .flex_1()
                .h_full()
                .items_center()
                .gap_2()
                .min_w(px(0.))
                .cursor(CursorStyle::OpenHand)
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                })
                .child(render_logo_mark(cx))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child("无相笔记"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(crumb),
                ),
        )
        // 右侧窗口控制：最小化 / 最大化 / 关闭。
        .child(render_window_controls(cx))
}

/// 标题栏右侧的三个窗口控制按钮。
fn render_window_controls(cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    h_flex()
        .items_center()
        .gap(px(2.))
        .child(window_control(
            IconName::Minus,
            "最小化",
            false,
            theme,
            |_, window, _| window.minimize_window(),
        ))
        .child(window_control(
            IconName::Square,
            "最大化",
            false,
            theme,
            |_, window, _| window.zoom_window(),
        ))
        .child(window_control(
            IconName::X,
            "关闭",
            true,
            theme,
            |_, window, _| window.remove_window(),
        ))
}

/// 单个窗口控制按钮：一个 30×30 的圆角方块，悬停时给出背景反馈；
/// 关闭按钮（danger）悬停呈朱砂，作为唯一的危险操作提示。
/// 用 `on_mouse_down` 直接调用 Window 的原生方法——系统标题栏已隐藏，必须自行实现。
fn window_control(
    icon: IconName,
    label: &'static str,
    danger: bool,
    theme: &Theme,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(format!("win-ctrl-{}", label))
        .size(px(30.))
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor(CursorStyle::PointingHand)
        .when(danger, |this| this.hover(|this| this.bg(cinnabar(theme))))
        .when(!danger, |this| this.hover(|this| this.bg(theme.muted)))
        .child(
            Icon::new(icon)
                .size(px(15.))
                .text_color(theme.foreground),
        )
        .on_mouse_down(MouseButton::Left, action)
}

/// 品牌标记：「一叠卡片」（2026-10-16 由「li」合字重制）——顶卡=朱砂（当前正在整理的卡），
/// 下方两条线=叠在下面的其余卡片；与 Card-native 定位一致，图标即一叠 Zettelkasten 卡片。
/// 渲染 assets/logo/logo-mark-bare.svg（裸标记版，无底色）。
/// gpui 的 svg 元素配 text_color 时整图单色重绘，故跟随主题前景色：
/// 浅色主题呈墨色、深色主题呈纸白，counter 保持透明。
fn render_logo_mark(cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    svg()
        .path("logo/logo-mark-bare.svg")
        .text_color(theme.foreground)
        .size(px(24.))
        .flex_shrink_0()
}

/// 卡脚：前后张导航（环形序列是兜底路径，主路径是卡身里的顺链摸瓜）。
/// 中槽是位置面包屑：第 N/M 张 · 短 ID——防迷路，不摆货架。
fn render_card_footer(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let entity_prev = state_entity.clone();
    let entity_next = state_entity.clone();
    let pos = match (state.position(), state.current()) {
        (Some((i, n)), Some(card)) => format!("第 {}/{} 张 · {}", i, n, short_id(&card.id)),
        _ => "空".to_string(),
    };
    StatusBar::new()
        .left(
            Button::new("card-prev")
                .ghost()
                .icon(IconName::ArrowLeft)
                .label("上一张")
                .on_click(move |_, _, cx| {
                    entity_prev.update(cx, |s, cx| {
                        s.step(-1);
                        cx.notify();
                    });
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(pos),
        )
        .right(
            Button::new("card-next")
                .ghost()
                .icon(IconName::ArrowRight)
                .label("下一张")
                .on_click(move |_, _, cx| {
                    entity_next.update(cx, |s, cx| {
                        s.step(1);
                        cx.notify();
                    });
                }),
        )
}

/// 「待处理的念头」引导框：临时 / 整理中状态的卡片，正文之后显示三问。
/// 朱砂只在这里以提醒的身份出现——它是注意力资源，不是装饰。
fn render_pending_callout(card: &Card, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let ink = cinnabar(theme);
    v_flex()
        .gap_3()
        .p_4()
        .rounded(px(4.))
        .border_l_2()
        .border_color(ink)
        .bg(theme.muted)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink)
                .child("待处理的念头"),
        )
        .child(
            v_flex()
                .gap_1()
                .font_family(READING_FONT)
                .text_base()
                .child("① 它在说什么？")
                .child("② 这对我意味着什么？")
                .child("③ 它与什么有关？"),
        )
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    Tag::new().with_variant(TagVariant::Secondary).child(if card.status
                        == CardStatus::Inbox
                    {
                        "未编号"
                    } else {
                        "整理中"
                    }),
                )
                .child(
                    Button::new("start-organizing")
                        .ghost()
                        .label("开始整理 →")
                        .on_click(|_, _, _| {}),
                ),
        )
}

/// 卡片唯一坐标的短形式（取尾部 4 位，卡头 / 卡脚 / 卡身共用）。
fn short_id(id: &NoteId) -> String {
    let s = id.to_string();
    let tail = &s[s.len().saturating_sub(4)..];
    format!("#{}", tail)
}

/// 朱砂：主题里映射在 danger 位——只用于待处理提醒、引线与链接。
fn cinnabar(theme: &Theme) -> Hsla {
    theme.danger
}

/// 应用自有资产源：品牌标记 SVG + gpui-kit 全量图标目录的链接。
///
/// gpui 的默认资产源是 `()`（`load()` 永远返回 `None`），必须显式注册；
/// 这里先把我们的品牌文件嵌进去，未命中的路径委托给 `AllAssets`。
/// 后续若要把图标目录瘦身，可把 `AllAssets` 换成 `icon_assets!` 精挑列表，
/// 或再链接更多自有 SVG。
#[derive(Clone, Copy)]
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        match path {
            "logo/logo-mark-bare.svg" => Ok(Some(Cow::Borrowed(include_bytes!(
                "../assets/logo/logo-mark-bare.svg"
            )))),
            _ => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        let mut assets = Vec::new();
        if path.is_empty() || "logo/logo-mark-bare.svg".starts_with(path) {
            assets.push("logo/logo-mark-bare.svg".into());
        }
        assets.extend(AllAssets.list(path)?);
        Ok(assets)
    }
}

/// 启用「纸上工作台」主题（`themes/emptynotes.json`，编译期内嵌）。
/// 纸白 / 墨 / 朱砂 / 暖灰白；深色为深墨 + 米白，并跟随系统深浅色。
fn apply_empty_notes_theme(cx: &mut App) {
    const THEME_JSON: &str = include_str!("../themes/emptynotes.json");

    if let Err(err) = ThemeRegistry::global_mut(cx).load_themes_from_str(THEME_JSON) {
        eprintln!("[EmptyNotes] 主题加载失败，回退默认主题: {err}");
        return;
    }

    // 先取出配置再改 Theme——`ThemeRegistry::global` 借走的是不可变引用。
    let (light, dark) = {
        let registry = ThemeRegistry::global(cx);
        (
            registry.themes().get("EmptyNotes Light").cloned(),
            registry.themes().get("EmptyNotes Dark").cloned(),
        )
    };

    if let (Some(light), Some(dark)) = (light, dark) {
        Theme::update(cx, |theme| {
            theme.light_theme = light;
            theme.dark_theme = dark;
        });
        // `change` 会重新应用当前模式的配置（颜色 / 圆角 / 阴影）。
        Theme::change(ThemeMode::Light, None, cx);
        // 跟随系统深浅色（设计稿 §4.5）。
        Theme::sync_system_appearance(None, cx);
    }
}

fn main() {
    // 必须注册资产源：默认的 `()` 会让所有 SVG（图标 + 品牌标记）
    // 在真机上静默加载失败，编译期抓不到。
    // AppAssets = 品牌标记 + gpui-kit 全量 Lucide 图标目录。
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            apply_empty_notes_theme(cx);

            let cards_path = PathBuf::from("data/cards.json");

            gpui_kit::open_window(
                WindowOptions {
                    // 隐藏系统标题栏但保留原生窗口边框（仍可拖拽缩放）：
                    // appears_transparent 只隐藏系统标题栏的视觉与控件，窗口边框/缩放由 OS 接管；
                    // 最小化/最大化/关闭按钮改为在自定义标题栏里手绘（见 render_title_bar）。
                    titlebar: Some(TitlebarOptions {
                        title: Some("无相笔记 · EmptyNotes".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |_, cx| {
                    let state = cx.new(|_| AppState::new(&cards_path));
                    cx.new(|cx| RootView::new(state.clone(), cx))
                },
            )
            .expect("failed to open EmptyNotes window");
        });
}
