//! 无相笔记 (EmptyNotes) — 主界面入口：一张卡即界面（2026-10-19 二次跃迁）。
//!
//! 设计系统（PRD §1.5 二次跃迁 + 桌面《UI 设计方案》）：
//! - 主题 `themes/emptynotes.json`：纸白 `#FAF9F6` / 墨 `#1C1B1A` /
//!   朱砂 `#B5443A` / 暖灰白 `#E8E4DC`；深色为深墨 `#16161A` + 米白。
//!   朱砂是稀缺的注意力资源——只用于待处理提醒、引线与链接，不做装饰。
//! - 排版：界面文字用系统无衬线；阅读区用衬线（Noto Serif SC，思源宋体同源），
//!   18px / 行高 1.75 / 行宽 ≤ 700px（约 38 个汉字）；元信息（ID/日期/出处）等宽。
//! - **一张卡即界面**：没有货架、没有收件箱、没有右面板。开机即一张卡的全幅展开态；
//!   标题栏 = 卡头（品牌 + ID 面包屑 + 窗口控件），卡身 = 全幅卡片
//!   （`CardView::full`，解剖 8 标记），卡脚 = 前后张导航。
//!   收藏癖的结构性根因（货架 / CARDS·N / 待入库）随之移除。
//! - **捕捉层（F3 MVP）**：任意界面选中文字 → ⌥⇧C → 模拟复制 + 读剪贴板 +
//!   前台窗口标题 → 主窗口浮现「呼吸线吸入条」→ 存为菩提（Fleeting 卡并落盘），
//!   或挂到当前卡。应用找你，不是你找应用。
//! - 导航 = 顺链摸瓜（卡身连接区芯片可点）→ 前后张序列 →（F4）登记册 → 全文搜索。
//!
//! 组件来自 gpui-kit 0.7.3（StatusBar / Button / Tag / Input）；卡身由
//! `ui::card_view::CardView` 渲染；Win32 平台能力（窗口拖拽 / 全局热键）在 `platform`。

mod platform;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::*;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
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
use emptynotes::storage::json::cards::{load_cards, save_cards};
use emptynotes::ui::card_view::{CardView, InLink, OnJump};

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 元信息等宽字体：ID / 日期 / 出处——索引卡打字机质感（v3 品味动作②）。
const MONO_FONT: &str = "Consolas";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;

/// 呼吸线吸入条的草稿：一次 ⌥⇧C 捕捉的成果，待在条里确认。
///
/// 「菩提」是卡的种子态——草稿确认后才成为一张真正的 Fleeting 卡。
struct CaptureDraft {
    /// 捕到的文字（剪贴板内容）。
    quote: String,
    /// 前台 App 名。
    app: Option<String>,
    /// 前台窗口标题。
    window_title: Option<String>,
    /// 捕捉时间（自动记录，用户不可编辑）。
    captured_at: DateTime<Utc>,
    /// 是否真捕到了新文字（与捕前剪贴板不同）。
    got_text: bool,
}

impl From<platform::CapturedText> for CaptureDraft {
    fn from(c: platform::CapturedText) -> Self {
        Self {
            quote: c.text,
            app: c.app,
            window_title: c.window_title,
            captured_at: Utc::now(),
            got_text: c.got_text,
        }
    }
}

/// 工作区状态：被渲染、被交互的单一数据源（直接持有 `Card` 序列）。
///
/// 三栏时代的筛选 / 视图切换 / 拖拽连线 / 组合面板全部随左栏一并删除——
/// 那张卡的全幅展开态就是整个界面，状态只剩下「当前是哪张卡」与「呼吸条草稿」。
struct AppState {
    /// 当前工作区里的全部卡片（按创建时间倒序，最新在前）。
    cards: Vec<Card>,
    /// 卡片库落盘路径（捕捉层建卡即存）。
    cards_path: PathBuf,
    /// 选中的卡片在 `cards` 中的下标；`None` 表示一张卡都还没有。
    selected: Option<usize>,
    /// 呼吸线吸入条草稿；`Some` = 条正在显示。
    capture: Option<CaptureDraft>,
    /// 「加一句我的问题（可选）」输入框状态。
    capture_question_state: gpui::Entity<InputState>,
}

impl AppState {
    fn new(
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
        cards_path: &Path,
        capture_signal: Arc<Mutex<Option<CaptureDraft>>>,
    ) -> Self {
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

        let capture_question_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("加一句我的问题（可选）"));

        // 全局热键信号轮询：后台 120ms 一拍，捕到草稿即开呼吸条。
        // 热键线程只写共享槽（不碰 gpui 状态），这里是唯一的消费点。
        let signal = Arc::clone(&capture_signal);
        cx.spawn(|this: gpui::WeakEntity<AppState>, cx: &mut gpui::AsyncApp| {
            // async 块要 'static：clone 一个 owned AsyncApp 再 move 进去，
            // 不能把 &mut 引用跨 await 持有。
            let mut cx = cx.clone();
            async move {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    let draft = signal.lock().unwrap().take();
                    if let Some(draft) = draft {
                        this.update(&mut cx, |state, cx| {
                            state.open_capture(draft);
                            cx.notify();
                        })
                        .ok();
                    }
                }
            }
        })
        .detach();

        Self {
            cards,
            cards_path: cards_path.to_path_buf(),
            // 开机即一张卡：没有货架可挑，第一张就是最新收入的那张。
            selected: None,
            capture: None,
            capture_question_state,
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

    /// 回链：别人的卡指向本卡的关系（入站连接，双向可达）。
    fn inlinks_of(&self, card: &Card) -> Vec<InLink> {
        self.cards
            .iter()
            .filter(|c| c.id != card.id)
            .flat_map(|c| {
                c.links
                    .iter()
                    .filter(|l| l.to == card.id)
                    .map(move |l| InLink {
                        from: c.id.clone(),
                        from_title: c.title.clone(),
                        rel: l.rel,
                    })
            })
            .collect()
    }

    /// 打开呼吸线吸入条（热键捕到内容时）。
    fn open_capture(&mut self, draft: CaptureDraft) {
        self.capture = Some(draft);
    }

    /// 确认捕捉：建一张 Fleeting 卡（菩提的种子）并落盘。
    /// `attach` = 同时挂一条「延伸」边到当前卡（引用，不复制）。
    fn confirm_capture(&mut self, attach: bool, window: &mut Window, cx: &mut App) {
        let Some(draft) = self.capture.take() else {
            return;
        };
        let question = self.capture_question_state.read(cx).value().to_string();
        let question = question.trim().to_string();
        let now = Utc::now();
        let id = NoteId::Timestamp(now.format("%Y%m%d%H%M%S").to_string());

        let mut card = Card::new(
            id.clone(),
            CardKind::Fleeting,
            capture_title(&draft.quote),
            Provenance {
                source_kind: SourceKind::Selection,
                title: draft.window_title.clone(),
                url: None,
                app: draft.app.clone(),
                window: draft.window_title.clone(),
                captured_at: draft.captured_at,
            },
            now,
        );
        card.status = CardStatus::Inbox;
        card.blocks.push(Block::quote(draft.quote.clone(), id));
        if !question.is_empty() {
            card.blocks.push(Block::text(format!("我的问题：{}", question)));
        }
        if attach {
            if let Some(cur) = self.current() {
                card.links.push(Link {
                    to: cur.id.clone(),
                    rel: RelationKind::Extend,
                    why: Some("捕获时挂靠".into()),
                });
            }
        }

        self.cards.insert(0, card);
        self.selected = Some(0);
        self.persist_cards();
        self.capture_question_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 取消捕捉：丢弃草稿，清空输入。
    fn cancel_capture(&mut self, window: &mut Window, cx: &mut App) {
        self.capture = None;
        self.capture_question_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 卡片库落盘（单文件整体覆写）。失败静默——MVP 不阻断交互。
    fn persist_cards(&self) {
        let _ = save_cards(&self.cards_path, &self.cards);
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

/// 从引文取卡标题：首行非空、截断 24 字；空引文给占位名。
fn capture_title(quote: &str) -> String {
    let first = quote
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    if first.is_empty() {
        "未命名捕获".to_string()
    } else {
        truncate_chars(first, 24)
    }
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
                            .child(render_full_card(&state, &state_entity, cx))
                            // 卡脚：前后张导航 + 位置面包屑
                            .child(render_card_footer(&state, &state_entity, cx)),
                    ),
            )
            // 呼吸线吸入条：⌥⇧C 捕到内容时，桌面压暗，纸条浮现
            .when_some(state.capture.as_ref(), |this, draft| {
                this.child(render_capture_strip(draft, &state, &state_entity, cx))
            })
    }
}

/// 卡身：一张卡的全幅展开态。滚动区内居中，行宽 ≤700px。
/// 一张卡都还没有时给空态提示（不摆货架）。
fn render_full_card(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    match state.current() {
        None => render_no_card(cx),
        Some(card) => {
            let card = card.clone();
            let inlinks = state.inlinks_of(&card);
            // 顺链摸瓜：点卡身的关系芯片 → 跳到目标卡（直链是链接强度序第一条）。
            let entity = state_entity.clone();
            let on_jump: OnJump = Rc::new(move |id: &NoteId, _, cx| {
                entity.update(cx, |state, cx| {
                    if let Some(idx) = state.cards.iter().position(|c| &c.id == id) {
                        state.selected = Some(idx);
                        cx.notify();
                    }
                });
            });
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
                                        // 解剖 8 标记全幅落位（类型/状态/ID/标题/正文/连接/回链/来源）
                                        .child(CardView::full(
                                            card.clone(),
                                            inlinks,
                                            Some(on_jump),
                                        ))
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

/// 呼吸线吸入条：⌥⇧C 捕到内容后，窗口中央浮现一张小纸条——
/// 刊头（呼吸点）/ 引文预览 / 出处行 / 我的问题 / 两个出口。
/// Esc 取消尚未接入（焦点管理待 gpui 键盘通路，先用「取消」文字按钮）。
fn render_capture_strip(
    draft: &CaptureDraft,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let ink = cinnabar(theme);
    let entity_save = state_entity.clone();
    let entity_attach = state_entity.clone();
    let entity_cancel = state_entity.clone();
    let attach_label = match state.current() {
        Some(c) => format!("挂到 {}", short_id(&c.id)),
        None => "挂到当前卡".to_string(),
    };
    let mut provenance_parts: Vec<String> = Vec::new();
    if let Some(app) = &draft.app {
        provenance_parts.push(app.clone());
    }
    if let Some(title) = &draft.window_title {
        provenance_parts.push(title.clone());
    }
    provenance_parts.push(draft.captured_at.format("%H:%M:%S").to_string());

    div()
        .absolute()
        .size_full()
        .bg(gpui::black().opacity(0.35)) // 桌面压暗，突出纸条
        .flex()
        .items_center()
        .justify_center()
        .child(
            v_flex()
                .w_full()
                .max_w(px(560.))
                .mx_6()
                .p_6()
                .gap_4()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.background)
                .shadow_md()
                // 刊头：呼吸点 + 「吸气 · 新的菩提」+ 取消
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(div().size(px(8.)).rounded_full().bg(ink))
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("吸气 · 新的菩提"),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .id("capture-cancel")
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .cursor(CursorStyle::PointingHand)
                                .child("取消")
                                .on_click(move |_, window, cx| {
                                    entity_cancel.update(cx, |s, cx| {
                                        s.cancel_capture(window, cx);
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                // 引文预览（朱砂引线）；没捕到新文字时给指引
                .child(if draft.got_text {
                    // 外层普通 div 包住滚动区：统一 if/else 两分支的具体类型
                    //（`overflow_y_scrollbar()` 返回 Scrollable<Div>，不是 Div）。
                    div().child(
                        div()
                            .max_h(px(200.))
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .border_l_2()
                                    .border_color(ink)
                                    .pl_3()
                                    .font_family(READING_FONT)
                                    .text_base()
                                    .line_height(rems(1.6))
                                    .child(draft.quote.clone()),
                            ),
                    )
                } else {
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("没捕到新文字——先在源界面选中文字，再按 ⌥⇧C")
                })
                // 出处行：等宽。App · 窗口标题 · 时间（自动带，不可改）
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(format!("出处 · {}", provenance_parts.join(" · "))),
                )
                // 我的问题（可选）：自己的话从这一步开始
                .child(
                    Input::new(&state.capture_question_state)
                        .id("capture-question")
                        .w_full(),
                )
                // 出口：存为菩提（主操作）/ 挂到当前卡（引用，不复制）
                .child(
                    h_flex()
                        .gap_2()
                        .child(
                            Button::new("capture-save")
                                .primary()
                                .flex_1()
                                .icon(IconName::Check)
                                .label("存为菩提")
                                .on_click(move |_, window, cx| {
                                    entity_save.update(cx, |s, cx| {
                                        s.confirm_capture(false, window, cx);
                                        cx.notify();
                                    });
                                }),
                        )
                        .child(
                            Button::new("capture-attach")
                                .ghost()
                                .flex_1()
                                .icon(IconName::Link2)
                                .label(attach_label)
                                .on_click(move |_, window, cx| {
                                    entity_attach.update(cx, |s, cx| {
                                        s.confirm_capture(true, window, cx);
                                        cx.notify();
                                    });
                                }),
                        ),
                ),
        )
}

/// 卡头（自定义标题栏，替代被 `appears_transparent` 隐藏的系统标题栏）：
/// - 左侧品牌区可拖拽移动窗口（Win32 `WM_NCLBUTTONDOWN + HTCAPTION`，
///   因为 gpui 的 `start_window_move` 在 Windows 是空实现）；
/// - 品牌之后是 ID 面包屑：你在哪张卡的展开态（防迷路）；
/// - 右侧手绘最小化 / 最大化 / 关闭按钮（原生控件已不存在）。
/// 朱砂只留给「关闭」的悬停态，作为唯一的危险操作提示。
fn render_title_bar(state: &AppState, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let crumb_id = state.current().map(|c| short_id(&c.id));
    let crumb_title = state
        .current()
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "空".to_string());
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
                .on_mouse_down(MouseButton::Left, |_, _, _| {
                    // Windows：gpui 的 start_window_move 是空实现，走平台层自己发消息。
                    platform::begin_window_drag();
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
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .when_some(crumb_id, |this, id| this.child(id)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(crumb_title),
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
///
/// **布局坑（2026-10-19 修复）**：gpui 的 `div()` 默认 `display: Block`，
/// `items_center()/justify_center()` 是 flex 属性、对 Block 容器完全无效——
/// 图标会贴在方框左上角。必须用 `h_flex()`（显式 flex 行）才能真正居中。
fn window_control(
    icon: IconName,
    label: &'static str,
    danger: bool,
    theme: &Theme,
    action: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    h_flex()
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
                .font_family(MONO_FONT)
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
            // 热键线程与 UI 层之间的唯一通道：线程写、轮询任务读。
            let capture_signal = Arc::new(Mutex::new(None));

            // 全局热键 ⌥⇧C：独立线程监听（Win32 RegisterHotKey），
            // 命中即模拟 Ctrl+C 复制前台选区，连同出处线索写进共享槽。
            platform::spawn_capture_hotkey({
                let signal = Arc::clone(&capture_signal);
                move |captured| {
                    *signal.lock().unwrap() = Some(CaptureDraft::from(captured));
                }
            });

            gpui_kit::open_window(
                WindowOptions {
                    // 隐藏系统标题栏但保留原生窗口边框（仍可拖拽缩放）：
                    // appears_transparent 只隐藏系统标题栏的视觉与控件，窗口边框/缩放由 OS 接管；
                    // 最小化/最大化/关闭按钮改为在自定义标题栏里手绘（见 render_title_bar），
                    // 窗口移动由平台层补发 WM_NCLBUTTONDOWN（gpui 在 Windows 未实现）。
                    titlebar: Some(TitlebarOptions {
                        title: Some("无相笔记 · EmptyNotes".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let state = cx.new(|cx| {
                        AppState::new(window, cx, &cards_path, Arc::clone(&capture_signal))
                    });
                    cx.new(|cx| RootView::new(state.clone(), cx))
                },
            )
            .expect("failed to open EmptyNotes window");
        });
}
