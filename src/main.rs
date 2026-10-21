//! 无相笔记 (EmptyNotes) — 屏幕右缘一道缝，缝的另一侧是一个极简的容器（2026-10-21 重构）。
//!
//! 三个场景，三种注意力姿态，各自独立成一个界面：
//! ① **捕获**：浮动透明卡——整窗只有文字（捕到的原文压暗两档 + 正在写的话 +
//!    「存 ⏎」「弃 Esc」）。零摩擦，不承载落位仪式。存下的卡裸进 `Inbox`，
//!    化作一道流光顺着屏幕右缘那道细线被吸进去——线的另一侧就是②。
//! ② **里侧**（主窗）：一个极简克制的容器，容纳积累下来的所有卡片。
//!    整窗只有一种视觉元素——一行一卡（色点：色相 = 状态、明度 = 新鲜度）。
//!    没有刊头、没有图例、没有按钮阵列。Esc = 收起，退回屏幕右缘那道缝。
//! ③ **写作**：1080×760 独立窗，左 = 一张纸（状态点 / 标题 / 衬线正文 / 底部两个词
//!    「完成」「落位」），右 = 一侧摆着「需要的卡」。Esc = 完成。
//!
//! 那道缝（`platform::spawn_edge_thread`）：屏幕右缘一条 3px 的朱砂细线，常驻、
//! 置顶、永不被激活。常态几乎不可见；有待落位的卡时按呼吸相位泛光；写入一张卡时
//! 一道光灌进线里再流走；点它 → 把「里侧」拉回眼前。
//!
//! 设计系统（PRD §1.5 二次跃迁 + §9.4 三场景分治）：
//! - 主题 `themes/emptynotes.json`：纸白 `#FAF9F6` / 墨 `#1C1B1A` /
//!   朱砂 `#B5443A` / 暖灰白 `#E8E4DC`；深色为深墨 `#16161A` + 米白。
//!   朱砂是稀缺的注意力资源——只用于待处理提醒、引线与那道缝，不做装饰。
//! - 排版：界面文字用系统无衬线；卡片标题与正文用衬线（Noto Serif SC，思源宋体同源），
//!   18px / 行高 1.75 / 行宽 ≤ 700px（约 38 个汉字）；元信息（ID/日期/出处）等宽。
//! - **优雅 = 减法，一屏一种视觉语法**：每次加东西先数语法种类数，多于一种就降级为文字层级。
//! - 落位纪律：裸链（只连不说为什么）在创建时就被拦住，理由落进 `Link.why`。
//!
//! 组件来自 gpui-kit 0.7.3（Button / Input / Textarea / Icon）；Win32 平台能力
//! （窗口拖拽 / 全局热键 / 屏幕右缘的缝）在 `platform`。

mod platform;

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    point, px, size, App, Bounds, Div, FontWeight, Hsla, InteractiveElement, KeyDownEvent,
    MouseButton, Render, Stateful, TitlebarOptions, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind,
};
use gpui_kit::*;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::component::{ActiveTheme, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::assets::{AllAssets, IconName};

use chrono::{DateTime, Utc};

use emptynotes::card::{
    Block, BlockKind, Card, CardKind, CardStatus, Link, Provenance, RelationKind, SourceKind,
};
use emptynotes::id::NoteId;
use emptynotes::storage::json::cards::{load_cards, save_cards};
use emptynotes::ui::card_view::InLink;

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 元信息等宽字体：ID / 日期 / 出处——索引卡打字机质感（v3 品味动作②）。
const MONO_FONT: &str = "Consolas";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;
/// 悬浮捕捉卡无人理会的自动存盘时限（秒）：不处理也能存下来，绝不丢字。
const STRIP_AUTOSAVE_SECS: i64 = 15;

/// 呼吸线吸入条的草稿：一次 ⌥⇧C / ⌥⇧X 捕捉的成果，待在条里确认。
///
/// 「菩提」是卡的种子态——草稿确认后才成为一张真正的卡（文本→Fleeting，图像→Source）。
struct CaptureDraft {
    /// 捕到的文字（剪贴板内容）。
    quote: String,
    /// 前台 App 名。
    app: Option<String>,
    /// 前台窗口标题。
    window_title: Option<String>,
    /// best-effort 出处坐标（URL / 文件路径）。
    location: Option<String>,
    /// 截图等原始素材（DIB 字节）；文本捕获为 `None`。
    media_dib: Option<Vec<u8>>,
    /// 捕捉时间（自动记录，用户不可编辑）。
    captured_at: DateTime<Utc>,
    /// 是否真捕到了新文字（与捕前剪贴板不同）。
    got_text: bool,
    /// 选区/光标屏幕坐标（逻辑像素），用于把捕捉框锚定在选中内容旁边。
    anchor: Option<(f32, f32)>,
}

impl From<platform::CapturedText> for CaptureDraft {
    fn from(c: platform::CapturedText) -> Self {
        Self {
            quote: c.text,
            app: c.app,
            window_title: c.window_title,
            location: c.location,
            media_dib: c.media,
            captured_at: Utc::now(),
            got_text: c.got_text,
            anchor: c.anchor,
        }
    }
}

/// 收到一次捕捉后要做的事。**开窗动作一律在 AppState 更新之外执行**（见
/// `AppState::receive_capture` 的说明：`open_window` 会同步 draw 新窗口）。
enum CaptureAction {
    /// 关掉这张旧的悬浮捕捉卡（可能为 None）。
    Close(Option<gpui::WindowHandle<gpui_kit::base::Root>>),
    /// 关掉旧的（若有），再开一张新的悬浮捕捉卡。
    OpenCard {
        close_old: Option<gpui::WindowHandle<gpui_kit::base::Root>>,
    },
}

/// 开一张悬浮捕捉卡：锚定在「选中内容旁边」（选区结束处正下方，越界则翻到上方/左侧），
/// 偏虚、不硬、抢焦点——出现即可直接打字、按钮首点即应。
///
/// 必须在 AppState 的 `update` 之外调用——`open_window` 会同步渲染新窗口，
/// 而新窗口的 render 要读 AppState。
fn open_capture_card(
    state_entity: &gpui::Entity<AppState>,
    cx: &mut App,
) -> Option<gpui::WindowHandle<gpui_kit::base::Root>> {
    let card_size = size(px(440.), px(360.));
    let display = cx
        .displays()
        .first()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1920.), px(1080.)),
        });
    // 锚点：选区结束处（屏幕逻辑坐标）；无则用屏幕右下角回退。
    let anchor = state_entity
        .read(cx)
        .capture
        .as_ref()
        .and_then(|d| d.anchor)
        .map(|(x, y)| point(px(x), px(y)));
    let origin = match anchor {
        Some(p) => {
            // 框浮在选区正下方，留出 12px 呼吸；先试下方，越界再翻到上方 / 左侧。
            let mut o = point(p.x + px(8.), p.y + px(12.));
            if o.x + card_size.width > display.origin.x + display.size.width {
                o.x = p.x - card_size.width - px(8.);
            }
            if o.y + card_size.height > display.origin.y + display.size.height {
                o.y = p.y - card_size.height - px(12.);
            }
            // 极端小屏仍夹进可见区，避免跑到屏幕外。
            o.x = o.x
                .max(display.origin.x + px(8.))
                .min(display.origin.x + display.size.width - card_size.width - px(8.));
            o.y = o.y
                .max(display.origin.y + px(8.))
                .min(display.origin.y + display.size.height - card_size.height - px(8.));
            o
        }
        None => point(
            display.origin.x + display.size.width - card_size.width - px(24.),
            display.origin.y + display.size.height - card_size.height - px(80.),
        ),
    };
    let entity = state_entity.clone();
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: card_size,
            })),
            titlebar: None, // 无边框：捕捉卡自己就是全部 chrome
            focus: true,   // 抢焦点——捕捉框一出现就是当下注意力所在，可直接打字
            kind: WindowKind::PopUp, // 置顶 + 不进任务栏
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent, // 偏虚：窗口本体透明，只露柔化面板
            ..Default::default()
        },
        |window, cx| {
            // 捕捉卡视图 + 观察 AppState 驱动呼吸动画。
            let view = cx.new(|cx| {
                cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                CaptureCardView {
                    state: entity.clone(),
                    focused_once: false,
                }
            });
            // 与主窗口同构：根必须是 base::Root——主题底色 / 全局文字色 /
            // 文字选区层都由它（注册的全局插件）提供，裸视图会渲染成黑底黑字。
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        },
    )
    .ok()
}

/// 「里侧」的根视图：屏幕右缘那道缝的另一边。
///
/// 极简克制到什么程度——整窗只有一种视觉元素：一行一卡。
/// 没有刊头、没有图例、没有按钮阵列、没有分排标签；颜色只承载信息
/// （色点：色相 = 状态、明度 = 新鲜度），其余全是文字层级。
/// Esc = 收起这道门，退回屏幕右缘那道缝。
struct InnerView {
    state: gpui::Entity<AppState>,
}

impl InnerView {
    fn new(state: gpui::Entity<AppState>, cx: &mut gpui::Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

impl Render for InnerView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let state = self.state.read(cx);
        let theme = cx.theme();
        let entity = self.state.clone();
        let esc_entity = entity.clone();
        let shown = state.filtered_cards(cx);
        let querying = !state.registry_query(cx).is_empty();

        v_flex()
            .size_full()
            .bg(theme.popover)
            .text_color(theme.foreground)
            // Esc = 收起：卡片都在线的另一侧，随时可以再拉开。
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "Escape" {
                    esc_entity.update(cx, |s, cx| {
                        s.cancel_connect(window, cx);
                        cx.notify();
                    });
                    window.minimize_window();
                }
            })
            .child(render_inner_title_bar(&state, &entity, cx))
            // 筛选线：不占地方的一行字，打字即过滤；没内容时几乎不存在。
            .child(
                div()
                    .w_full()
                    .max_w(px(640.))
                    .mx_auto()
                    .px_4()
                    .pt_2()
                    .child(
                        Input::new(&state.registry_query_state)
                            .id("inner-query")
                            .w_full()
                            .font_family(MONO_FONT)
                            .text_xs(),
                    ),
            )
            // 一行一卡：整窗唯一的视觉语法。
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .size_full()
                            .overflow_y_scrollbar()
                            .child(
                                v_flex()
                                    .w_full()
                                    .max_w(px(640.))
                                    .mx_auto()
                                    .pb_6()
                                    .when(shown.is_empty(), |this| {
                                        this.child(
                                            div()
                                                .py_10()
                                                .text_sm()
                                                .text_color(theme.muted_foreground)
                                                .child(if querying {
                                                    "没有命中。"
                                                } else {
                                                    "还空着——去别处选中文字按 ⌥⇧C，或在右上角写一张。"
                                                }),
                                        )
                                    })
                                    .children(shown.iter().map(|card| {
                                        let cid = card.id.clone();
                                        let jump = entity.clone();
                                        let fill = spine_color(
                                            card.status,
                                            freshness(card.created),
                                            theme,
                                        );
                                        h_flex()
                                            .id(format!("inner-row-{}", short_id(&cid)))
                                            .w_full()
                                            .h(px(34.))
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_3()
                                            .px_4()
                                            .rounded(px(4.))
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(|this| this.bg(theme.muted))
                                            .on_click(move |_, _, cx| {
                                                jump.update(cx, |s, cx| s.request_write(&cid, cx));
                                            })
                                            .child(
                                                div()
                                                    .size(px(6.))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(fill),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .font_family(READING_FONT)
                                                    .text_base()
                                                    .child(if card.title.is_empty() {
                                                        card_snippet(card)
                                                    } else {
                                                        card.title.clone()
                                                    }),
                                            )
                                    })),
                            ),
                    ),
            )
    }
}

/// 「里侧」的标题栏：极简到只剩品牌、计数、一张新纸的入口。
/// 系统标题栏被 `appears_transparent` 隐藏，这里自绘（含窗口控件）。
fn render_inner_title_bar(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let entity_new = state_entity.clone();
    let count = if !state.registry_query(cx).is_empty() {
        format!("{} / {}", state.filtered_cards(cx).len(), state.cards.len())
    } else {
        format!("{}", state.cards.len())
    };
    h_flex()
        .id("inner-titlebar")
        .h(px(38.))
        .w_full()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .px_3()
        .bg(theme.popover)
        .border_b_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .flex_1()
                .h_full()
                .items_center()
                .gap_2()
                .min_w(px(0.))
                .cursor(CursorStyle::OpenHand)
                .on_mouse_down(MouseButton::Left, |_, _, _| {
                    platform::begin_window_drag();
                })
                .child(render_logo_mark(cx))
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(count),
                ),
        )
        .child(
            h_flex()
                .items_center()
                .gap_3()
                .child(
                    div()
                        .id("inner-new")
                        .font_family(READING_FONT)
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .cursor(CursorStyle::PointingHand)
                        .child("＋")
                        .on_click(move |_, _, cx| {
                            entity_new.update(cx, |state, cx| {
                                state.new_card(cx);
                                if let Some(id) = state.current().map(|c| c.id.clone()) {
                                    state.request_write(&id, cx);
                                }
                            });
                        }),
                )
                .child(render_window_controls(cx)),
        )
}

/// 开写作窗：一张纸 + 一侧摆需要的卡（场景③）。
/// 开窗约束同捕捉卡——`open_window` 内部同步 draw，必须在实体更新之外调用。
fn open_write_window(
    state_entity: &gpui::Entity<AppState>,
    card_id: &NoteId,
    cx: &mut App,
) -> Option<gpui::WindowHandle<gpui_kit::base::Root>> {
    let display = cx
        .displays()
        .first()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1920.), px(1080.)),
        });
    let win_size = size(px(1080.), px(760.));
    let origin = point(
        display.origin.x + ((display.size.width - win_size.width) / 2.).max(px(0.)),
        display.origin.y + ((display.size.height - win_size.height) / 2.).max(px(0.)),
    );
    let entity = state_entity.clone();
    let card_id = card_id.clone();
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: win_size,
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("无相笔记 · 写作".into()),
                appears_transparent: true,
                ..Default::default()
            }),
            focus: true,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| {
                cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                let mut v = WriteView {
                    state: entity.clone(),
                    card_id: card_id.clone(),
                };
                v.enter(window, cx);
                v
            });
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        },
    )
    .ok()
}

/// 写作窗的根视图：中间一张纸（标题 + 正文编辑器 + 工具栏），右栏摆「需要的卡」。
struct WriteView {
    state: gpui::Entity<AppState>,
    card_id: NoteId,
}

impl WriteView {
    /// 开窗即进入写作态：认下这张纸 + 正文灌进编辑器 + 把光标交给正文。
    fn enter(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.state.update(cx, |s, cx| {
            s.write_card = Some(self.card_id.clone());
            s.enter_writing(window, cx);
        });
        // 焦点放在实体更新之外：`&mut App` 上没有 focus_view。
        if let Some(ta) = self.state.read(cx).write_state.clone() {
            cx.focus_view(&ta, window);
        }
    }
}

impl Render for WriteView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl IntoElement {
        let state = self.state.read(cx);
        let theme = cx.theme();
        let entity = self.state.clone();
        let Some(card) = state
            .cards
            .iter()
            .find(|c| c.id == self.card_id)
            .cloned()
        else {
            return div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(desk_color(theme))
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("这张卡已经不在了。"),
                );
        };
        let needed = state.needed_cards(&card.id);
        let status_dot = match card.status {
            CardStatus::Inbox => theme.danger,
            CardStatus::Organizing => theme.warning,
            CardStatus::Linked => theme.info,
            CardStatus::Archived => theme.muted_foreground,
        };

        let entity_done = entity.clone();
        let entity_status = entity.clone();
        let entity_connect = entity.clone();
        let entity_esc = entity.clone();

        div()
            .size_full()
            .relative()
            // Esc：选择器开着就先收起它，否则 = 完成（回写正文并收起这张纸）。
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "Escape" {
                    entity_esc.update(cx, |s, cx| {
                        if s.connect.is_some() {
                            s.cancel_connect(window, cx);
                            return;
                        }
                        s.exit_writing(true, window, cx);
                        if let Some(h) = s.write_window.take() {
                            let _ = h.update(cx, |_, w, _| w.remove_window());
                        }
                        cx.notify();
                    });
                }
            })
            .child(
                h_flex()
                    .size_full()
                    .gap(px(16.))
                    .p(px(16.))
                    // ── 一张纸：标题 + 正文，底部一行字 ──
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.popover)
                            .shadow_md()
                            .overflow_hidden()
                            .p(px(28.))
                            // 纸上唯一的一行元信息：状态点（可点切）+ 坐标
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("write-status")
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(status_dot)
                                            .cursor(CursorStyle::PointingHand)
                                            .on_click(move |_, _, cx| {
                                                entity_status.update(cx, |s, cx| {
                                                    s.cycle_status(cx)
                                                });
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("write-id-grip")
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            // 把手：坐标不是字，是这张纸的檐——按住拖着走。
                                            .cursor(CursorStyle::OpenHand)
                                            .on_mouse_down(MouseButton::Left, |_, _, _| {
                                                platform::begin_window_drag_at_cursor();
                                            })
                                            .child(short_id(&card.id)),
                                    ),
                            )
                            .when_some(state.write_title_state.as_ref(), |this, ts| {
                                this.child(
                                    Input::new(ts)
                                        .id("write-title")
                                        .w_full()
                                        .max_w(px(READING_MEASURE))
                                        .font_family(READING_FONT)
                                        .text_2xl(),
                                )
                            })
                            .when_some(state.write_state.as_ref(), |this, ta| {
                                this.child(
                                    Textarea::new(ta)
                                        .w_full()
                                        .max_w(px(READING_MEASURE))
                                        .flex_1()
                                        .min_h(px(240.))
                                        .font_family(READING_FONT)
                                        .text_lg()
                                        .line_height(rems(1.75))
                                        .p(px(0.))
                                        .bg(gpui::transparent_black())
                                        .border(px(0.)),
                                )
                            })
                            // 底部只有两个词——不是按钮，是字。
                            .child(
                                h_flex()
                                    .gap_4()
                                    .pt_2()
                                    .child(
                                        div()
                                            .id("write-done-word")
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .cursor(CursorStyle::PointingHand)
                                            .child("完成")
                                            .hover(|this| this.text_color(theme.foreground))
                                            .on_click(move |_, window, cx| {
                                                entity_done.update(cx, |s, cx| {
                                                    s.exit_writing(true, window, cx);
                                                    if let Some(h) = s.write_window.take() {
                                                        let _ = h.update(cx, |_, w, _| {
                                                            w.remove_window()
                                                        });
                                                    }
                                                    cx.notify();
                                                });
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("write-connect-word")
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .cursor(CursorStyle::PointingHand)
                                            .child("落位")
                                            .hover(|this| this.text_color(theme.foreground))
                                            .on_click(move |_, _, cx| {
                                                entity_connect.update(cx, |s, cx| {
                                                    s.open_connect(cx)
                                                });
                                            }),
                                    ),
                            ),
                    )
                    // ── 一侧：需要的卡 ──
                    .child(
                        v_flex()
                            .w(px(260.))
                            .h_full()
                            .flex_shrink_0()
                            .gap(px(4.))
                            .child(
                                div()
                                    .id("write-side-grip")
                                    .font_family(MONO_FONT)
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    // 把手②：侧栏抬头，同理可拖。
                                    .cursor(CursorStyle::OpenHand)
                                    .on_mouse_down(MouseButton::Left, |_, _, _| {
                                        platform::begin_window_drag_at_cursor();
                                    })
                                    .child(if needed.is_empty() {
                                        "还不需要别的卡".to_string()
                                    } else {
                                        format!("需要的卡 · {}", needed.len())
                                    }),
                            )
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_h_0()
                                    .gap(px(2.))
                                    .overflow_y_scrollbar()
                                    .children(needed.iter().map(|c| {
                                        let cid = c.id.clone();
                                        let jump = entity.clone();
                                        let fill = spine_color(
                                            c.status,
                                            freshness(c.created),
                                            theme,
                                        );
                                        h_flex()
                                            .id(format!("write-needed-{}", short_id(&cid)))
                                            .w_full()
                                            .h(px(28.))
                                            .flex_shrink_0()
                                            .items_center()
                                            .gap_2()
                                            .px_2()
                                            .rounded(px(4.))
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(|this| this.bg(theme.muted))
                                            .on_click(move |_, _, cx| {
                                                jump.update(cx, |s, cx| {
                                                    s.request_write(&cid, cx)
                                                });
                                            })
                                            .child(
                                                div()
                                                    .size(px(5.))
                                                    .rounded_full()
                                                    .flex_shrink_0()
                                                    .bg(fill),
                                            )
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_sm()
                                                    .child(if c.title.is_empty() {
                                                        card_snippet(c)
                                                    } else {
                                                        c.title.clone()
                                                    }),
                                            )
                                    })),
                            ),
                    ),
            )
            .when(state.connect.is_some(), |this| {
                this.child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(gpui::transparent_black())
                        .child(render_connect_picker(&state, &entity, cx)),
                )
            })
    }
}
/// 落位选择器：写作窗里挑「挂到哪张卡」时的浮层状态（无额外数据，只作开关）。
struct ConnectPicker {}

/// DIB 字节包成最小合法 BMP（补 14 字节 BITMAPFILEHEADER），零依赖。
fn dib_to_bmp_bytes(dib: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(dib.len() + 14);
    out.extend_from_slice(b"BM");
    let filesize = (dib.len() as u32) + 14;
    out.extend_from_slice(&filesize.to_le_bytes());
    out.extend_from_slice(&[0u8; 4]);
    out.extend_from_slice(&14u32.to_le_bytes());
    out.extend_from_slice(dib);
    out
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
            location: None,
            media_path: None,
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
            location: None,
            media_path: None,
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
            location: None,
            media_path: None,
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
            location: None,
            media_path: None,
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
            location: None,
            media_path: None,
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

/// 卡片正文（写作页的种子文本）：把所有 Text 块用空行拼接。
/// Quote/Annotation 不计入正文，留给阅读态单独呈现。
fn card_prose(card: &Card) -> String {
    card.blocks
        .iter()
        .filter(|b| matches!(b.kind, BlockKind::Text))
        .map(|b| b.content.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// 卡片摘要（整理台迷你卡用）：取第一块有意义的正文/引文，截断成单行提示。
fn card_snippet(card: &Card) -> String {
    let first = card
        .blocks
        .iter()
        .find(|b| !b.content.trim().is_empty())
        .map(|b| b.content.trim())
        .unwrap_or(card.title.as_str())
        .to_string();
    truncate_chars(&first, 56)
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

struct AppState {
    /// 当前工作区里的全部卡片（按创建时间倒序，最新在前）。
    cards: Vec<Card>,
    /// 卡片库落盘路径（捕捉层建卡即存）。
    cards_path: PathBuf,
    /// 选中的卡片在 `cards` 中的下标；`None` 表示一张卡都还没有。
    selected: Option<usize>,
    /// 历史轨迹：访问过的卡 ID（旧→新），用于上一步/下一步。
    history: Vec<NoteId>,
    /// 历史游标：指向当前所在的轨迹位置（len-1 = 最新）。
    history_cursor: usize,
    /// 呼吸线吸入条草稿；`Some` = 条正在显示。
    capture: Option<CaptureDraft>,
    /// 出手回链选择器；`Some` = 打开中。
    connect: Option<ConnectPicker>,
    /// 选择器筛选输入框状态。
    connect_query_state: gpui::Entity<InputState>,
    /// 落位仪式：「为什么挂到它」——一句话理由，落进 `Link.why`。
    /// 裸链（只连不说为什么）在创建时就被拦住（F3 纪律前移）。
    connect_why_state: gpui::Entity<InputState>,
    /// 场景① 捕捉卡里「自己的话」的多行编辑器（透明，只看到文字）。
    capture_note_state: gpui::Entity<TextareaState>,
    /// 书架搜索框（按标题 / 正文 / 出处实时过滤）。
    registry_query_state: gpui::Entity<InputState>,
    /// 阅读场景的悬浮捕捉卡窗口（`WindowKind::PopUp`，不抢焦点）。None = 未开。
    strip_window: Option<gpui::WindowHandle<gpui_kit::base::Root>>,
    /// 写作态：当前卡进入长文写作页（多行编辑器），非阅读态。
    writing: bool,
    /// 写作态的多行编辑器状态；仅在 `writing == true` 时持有。
    write_state: Option<gpui::Entity<TextareaState>>,
    /// 写作态的标题输入（一卡一念：标题就是一个想法）。
    write_title_state: Option<gpui::Entity<InputState>>,
    /// 场景③ 的写作窗（一次只摊开一张卡的纸页）。
    write_window: Option<gpui::WindowHandle<gpui_kit::base::Root>>,
    /// 写作窗里正在写的那张卡（关窗即回写）。
    write_card: Option<NoteId>,
    /// 开写作窗的意图：开窗必须在实体更新之外做（同捕捉卡的约束）。
    open_write: Option<NoteId>,
    /// 自身实体句柄（弱引用），用于方法内部触发重渲染通知。
    entity: Option<gpui::WeakEntity<AppState>>,
}

impl AppState {
    fn new(
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
        cards_path: &Path,
        capture_signal: Arc<Mutex<Option<CaptureDraft>>>,
        inner_signal: Arc<Mutex<bool>>,
    ) -> Self {
        let mut cards = load_cards(cards_path);
        cards.extend(seed_cards());
        // 去重：同一 ID 只保留一张（磁盘优先，seed 次之）。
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

        let capture_note_state = cx.new(|cx| TextareaState::new(window, cx));
        let registry_query_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("筛选…"));
        let connect_query_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("筛选卡片…"));
        let connect_why_state = cx.new(|cx| {
            InputState::new(window, cx).placeholder("为什么挂到它（一句话，必填）")
        });

        // InputState / TextareaState 只通知自己，依赖它们的视图（书架筛选 / 落位 why 校验）
        // 不会重渲染——把输入变化转发成 AppState 的通知，筛选才是实时的。
        cx.observe(&registry_query_state, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&capture_note_state, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&connect_query_state, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&connect_why_state, |_, _, cx| cx.notify())
            .detach();

        let mut state = Self {
            cards,
            cards_path: cards_path.to_path_buf(),
            // 开机即一张卡：没有货架可挑，第一张就是最新收入的那张。
            selected: None,
            history: Vec::new(),
            history_cursor: 0,
            capture: None,
            connect: None,
            connect_query_state,
            connect_why_state,
            capture_note_state,
            registry_query_state,
            strip_window: None,
            writing: false,
            write_state: None,
            write_title_state: None,
            write_window: None,
            write_card: None,
            open_write: None,
            entity: None,
        };

        if let Some(id) = state.current().map(|c| c.id.clone()) {
            state.record_visit(id);
        }

        // 全局热键信号轮询：后台常驻，捕到草稿即开呼吸条。
        // 关键约束：必须走 `AsyncApp::update_window`（内部 try_borrow_mut，
        // AppCell 被主线程借走时返回 Err，本 tick 静默跳过）。不能直接
        // `this.update(&mut cx, …)`——那条路径是 borrow_mut，主线程嵌套消息泵
        // （窗口拖拽模态循环等）期间重入即 `RefCell already borrowed` panic
        // （panic 跨 FFI 边界 → fail-fast → STATUS_STACK_BUFFER_OVERRUN 闪退）。
        let wnd = window.window_handle();
        let signal = Arc::clone(&capture_signal);
        cx.spawn(move |this: gpui::WeakEntity<AppState>, cx: &mut gpui::AsyncApp| {
            let mut cx = cx.clone();
            let mut ticks: u32 = 0;
            async move {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(120))
                        .await;
                    ticks = ticks.wrapping_add(1);
                    let draft = signal.lock().unwrap().take();
                    if let Some(draft) = draft {
                        let _ = cx.update_window(wnd, |_, _window, cx| {
                            if let Some(state) = this.upgrade() {
                                // ① 只更新状态，拿意图（开窗不能在 update 内做）。
                                let action = state.update(cx, |s, cx| {
                                    s.receive_capture(draft, cx)
                                });
                                // ② 在实体更新之外关旧窗 / 开新窗。
                                match action {
                                    CaptureAction::Close(old) => {
                                        if let Some(h) = old {
                                            h.update(cx, |_, w, _| w.remove_window()).ok();
                                        }
                                    }
                                    CaptureAction::OpenCard { close_old } => {
                                        if let Some(h) = close_old {
                                            h.update(cx, |_, w, _| w.remove_window()).ok();
                                        }
                                        if let Some(h) = open_capture_card(&state, cx) {
                                            state.update(cx, |s, _| s.strip_window = Some(h));
                                        }
                                    }
                                }
                            }
                        });
                    }
                    // 开写作窗的意图（场景③）：开窗在实体更新之外，同捕捉卡。
                    if ticks % 2 == 0 {
                        let _ = cx.update_window(wnd, |_, _, cx| {
                            if let Some(state) = this.upgrade() {
                                let want = state.update(cx, |s, _| s.open_write.take());
                                if let Some(id) = want {
                                    // 一次只摊开一张纸：先收起上一张（回写内容）。
                                    let old = state.update(cx, |s, _| s.write_window.take());
                                    if let Some(h) = old {
                                        h.update(cx, |_, w, _| w.remove_window()).ok();
                                    }
                                    if let Some(h) = open_write_window(&state, &id, cx) {
                                        state.update(cx, |s, _| s.write_window = Some(h));
                                    }
                                }
                            }
                        });
                    }
                    // 点屏幕右缘那道缝 → 把「里侧」拉回眼前。
                    if ticks % 4 == 0 {
                        let tapped = std::mem::take(&mut *inner_signal.lock().unwrap());
                        if tapped {
                            let _ = cx.update_window(wnd, |_, _, _| {
                                // 最小化 = 收进了缝里；点缝 = 再拉开。
                                platform::activate_our_window();
                            });
                        }
                    }
                    // 悬浮捕捉卡超时自动存盘。
                    if ticks % 6 == 0 {
                        let _ = cx.update_window(wnd, |_, window, cx| {
                            if let Some(state) = this.upgrade() {
                                // ① 状态侧：判定超时、落盘，交回待关句柄。
                                let to_close = state.update(cx, |state, cx| {
                                    let expired = state.strip_window.is_some()
                                        && state
                                            .capture
                                            .as_ref()
                                            .map(|d| {
                                                d.captured_at
                                                    + chrono::Duration::seconds(
                                                        STRIP_AUTOSAVE_SECS,
                                                    )
                                                    < Utc::now()
                                            })
                                            .unwrap_or(false);
                                    if expired {
                                        // 悬浮卡开了 15 秒还没确认 → 自动存下来，绝不丢字。
                                        state.confirm_capture(window, cx);
                                        let handle = state.strip_window.take();
                                        cx.notify();
                                        Some(handle)
                                    } else {
                                        None
                                    }
                                });
                                // ② 关窗：实体更新之外。
                                if let Some(handle) = to_close.flatten() {
                                    handle.update(cx, |_, w, _| w.remove_window()).ok();
                                    // 存下来了：一道流光顺线扫过——卡进了线的另一侧。
                                    platform::pulse_edge_breath(0);
                                }
                            }
                        });
                    }
                }
            }
        })
        .detach();

        // 开机即同步：上一回留下的待落位卡，一开机就让那道缝喘上气。
        let n = state.pending().len();
        platform::set_edge_intensity(if n == 0 {
            0
        } else {
            (96 + n * 24).min(255) as u8
        });

        state
    }

    /// 绑定自身实体弱引用（创建后调用一次），使方法内部能触发重渲染通知。
    fn bind(&mut self, entity: gpui::WeakEntity<AppState>) {
        self.entity = Some(entity);
    }

    /// 通知自身实体重渲染（gpui 的 `App::notify` 需要实体 ID）。
    fn notify_self(&self, cx: &mut App) {
        if let Some(entity) = self.entity.as_ref().and_then(|w| w.upgrade()) {
            cx.notify(entity.entity_id());
        }
    }

    /// 当前卡片。选中下标越界时回退首张（卡片集合变化时防止空白）。
    fn current(&self) -> Option<&Card> {
        match self.selected {
            Some(i) => self.cards.get(i).or_else(|| self.cards.first()),
            None => self.cards.first(),
        }
    }

    /// 记录一次访问（去重连续重复），并把游标推到最新。
    fn record_visit(&mut self, id: NoteId) {
        if self.history.last() != Some(&id) {
            self.history.push(id);
        }
        self.history_cursor = self.history.len().saturating_sub(1);
    }

    // ─────────────────── 三场景共用：取数 ───────────────────

    /// 待落位的卡（Inbox）：场景① 光条里呼吸的就是它们。
    fn pending(&self) -> Vec<&Card> {
        self.cards
            .iter()
            .filter(|c| c.status == CardStatus::Inbox)
            .collect()
    }

    /// 请求开某张卡的写作窗（场景③）。只置意图——开窗由轮询循环在实体更新之外做。
    fn request_write(&mut self, id: &NoteId, cx: &mut App) {
        if let Some(idx) = self.cards.iter().position(|c| &c.id == id) {
            self.selected = Some(idx);
            self.record_visit(id.clone());
        }
        self.open_write = Some(id.clone());
        self.notify_self(cx);
    }

    /// 写作窗一侧摆的「需要的卡」：这张卡的出链目标 + 指向它的回链卡（去重）。
    fn needed_cards(&self, id: &NoteId) -> Vec<&Card> {
        let mut ids: Vec<NoteId> = Vec::new();
        if let Some(card) = self.cards.iter().find(|c| &c.id == id) {
            ids.extend(card.links.iter().map(|l| l.to.clone()));
            ids.extend(self.inlinks_of(card).into_iter().map(|l| l.from));
        }
        let mut out = Vec::new();
        for i in ids {
            if i == *id || out.iter().any(|c: &&Card| c.id == i) {
                continue;
            }
            if let Some(c) = self.cards.iter().find(|c| c.id == i) {
                out.push(c);
            }
        }
        out
    }

    /// 整理台搜索：当前查询串（空 = 全部）。
    fn registry_query(&self, cx: &App) -> String {
        self.registry_query_state.read(cx).value().trim().to_string()
    }

    /// 整理台搜索：命中的卡（标题 / 正文块 / 出处 任一含查询串，不区分大小写）。
    fn filtered_cards(&self, cx: &App) -> Vec<&Card> {
        let q = self.registry_query(cx);
        if q.is_empty() {
            return self.cards.iter().collect();
        }
        let q = q.to_lowercase();
        self.cards
            .iter()
            .filter(|c| {
                if c.title.to_lowercase().contains(&q) {
                    return true;
                }
                if c.blocks
                    .iter()
                    .any(|b| b.content.to_lowercase().contains(&q))
                {
                    return true;
                }
                let p = &c.provenance;
                [&p.title, &p.app, &p.window, &p.location]
                    .iter()
                    .filter_map(|o| o.as_ref())
                    .any(|s| s.to_lowercase().contains(&q))
            })
            .collect()
    }

    /// 手动建卡：不靠 ⌥⇧C 也能开一张新纸——空卡落盘，随后由调用方开写作窗。
    /// 出处记为「手记」（无外部来源），类型 Permanent：写出来的东西就是成品，不是种子。
    fn new_card(&mut self, cx: &mut App) {
        let now = Utc::now();
        let id = NoteId::Timestamp(now.format("%Y%m%d%H%M%S").to_string());
        let mut card = Card::new(
            id,
            CardKind::Permanent,
            "",
            Provenance {
                source_kind: SourceKind::Manual,
                title: None,
                url: None,
                app: None,
                window: None,
                location: None,
                media_path: None,
                captured_at: now,
            },
            now,
        );
        // 自己开笔写的卡不是等着被消化的种子：一出生就是成品，不进待落位。
        card.status = CardStatus::Linked;
        self.cards.insert(0, card);
        self.selected = Some(0);
        self.persist_cards();
        if let Some(id) = self.current().map(|c| c.id.clone()) {
            self.record_visit(id);
        }
        self.notify_self(cx);
    }

    /// 写作窗里那张纸：优先写作窗持有的卡，其次书架上的选中卡。
    fn write_target(&self) -> Option<NoteId> {
        self.write_card
            .clone()
            .or_else(|| self.current().map(|c| c.id.clone()))
    }

    /// 推进卡片状态（呼吸：Inbox → Organizing → Linked → Archived → Inbox 循环）。
    fn cycle_status(&mut self, cx: &mut App) {
        let Some(id) = self.write_target() else {
            return;
        };
        let Some(idx) = self.cards.iter().position(|c| c.id == id) else {
            return;
        };
        if let Some(card) = self.cards.get_mut(idx) {
            card.status = match card.status {
                CardStatus::Inbox => CardStatus::Organizing,
                CardStatus::Organizing => CardStatus::Linked,
                CardStatus::Linked => CardStatus::Archived,
                CardStatus::Archived => CardStatus::Inbox,
            };
            card.updated = Utc::now();
            self.persist_cards();
        }
        self.notify_self(cx);
    }

    /// 进入写作态：把当前卡的正文（所有 Text 块拼接）灌进多行编辑器，并聚焦。
    /// 写作页 = 一张 Permanent 卡展开成写作界面（连续统 L4→写作态）；编辑重心从
    /// 「读一条」变「写一长篇」，但本质仍是同一张卡。
    fn enter_writing(&mut self, window: &mut Window, cx: &mut App) {
        let Some(id) = self.write_target() else {
            return;
        };
        let Some(card) = self.cards.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        let seed = card_prose(&card);
        let ta = cx.new(|cx| TextareaState::new(window, cx));
        ta.update(cx, |s, cx| {
            s.set_value(seed, window, cx);
        });
        let title_state = cx.new(|cx| {
            InputState::new(window, cx).placeholder("标题 = 一个想法（一卡一念）")
        });
        title_state.update(cx, |s, cx| {
            s.set_value(card.title.clone(), window, cx);
        });
        self.write_state = Some(ta.clone());
        self.write_title_state = Some(title_state);
        self.writing = true;
        // 注：焦点交给用户点击进入——`&mut App` 上无 `focus_view`，
        // 且编辑器点击即聚焦，无需强抢。
        self.notify_self(cx);
    }

    /// 退出写作态：把编辑器内容回写当前卡的 Text 块（保留 Quote/Annotation），
    /// 落盘。`save=false` 时丢弃编辑（取消）。
    fn exit_writing(&mut self, save: bool, _window: &mut Window, cx: &mut App) {
        let idx = self
            .write_target()
            .and_then(|id| self.cards.iter().position(|c| c.id == id));
        if let (Some(ta), Some(title_state), Some(idx)) =
            (self.write_state.take(), self.write_title_state.take(), idx)
        {
            if save {
                let text = ta.read(cx).value().to_string();
                let title = title_state.read(cx).value().to_string();
                if let Some(card) = self.cards.get_mut(idx) {
                    card.title = title.trim().to_string();
                    // 正文 = 写作页里写的东西；引用/批注块原样保留。
                    let mut blocks: Vec<Block> = card
                        .blocks
                        .iter()
                        .filter(|b| !matches!(b.kind, BlockKind::Text))
                        .cloned()
                        .collect();
                    let text = text.trim().to_string();
                    if !text.is_empty() {
                        blocks.push(Block::text(text));
                    }
                    card.blocks = blocks;
                    card.updated = Utc::now();
                    self.persist_cards();
                }
            }
        }
        self.writing = false;
        self.write_card = None;
        self.notify_self(cx);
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

    /// 收到一次捕捉：**只更新状态**，返回「接下来要做什么」的意图交给调用方执行。
    ///
    /// 为什么开窗不在这里做——`App::open_window` 内部会同步 `window.draw()`
    /// （gpui 源码 app.rs:1520，为避免 DispatchTree 空节点崩溃而必须首帧即绘）；
    /// 此时 `CaptureCardView::render` 要 `read` AppState，而 AppState 正被
    /// `update` 租赁中 → `cannot read … while it is already being updated` panic。
    /// 所以开窗一律由调用方在实体更新之外执行。
    fn receive_capture(
        &mut self,
        draft: CaptureDraft,
        cx: &mut gpui::Context<Self>,
    ) -> CaptureAction {
        let close_old = self.strip_window.take();

        let has_content = draft.got_text || draft.media_dib.is_some();
        if !has_content {
            // 没选中内容：不开卡，只轻呼吸一下示意「听到了」。
            platform::pulse_edge_breath(0);
            cx.notify();
            return CaptureAction::Close(close_old);
        }
        self.capture = Some(draft);
        cx.notify();
        // 场景① 恒为一张浮动透明卡：不管用户在读网页还是在书架上，
        // 捕到的东西都浮在光标旁边等一句话（存 / 弃），不带任何 chrome。
        CaptureAction::OpenCard { close_old }
    }


    /// 取消捕捉：丢弃草稿，清空输入。
    fn cancel_capture(&mut self, window: &mut Window, cx: &mut App) {
        self.capture = None;
        self.capture_note_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.notify_self(cx);
    }

    /// 确认捕捉：建一张卡（菩提的种子）并落盘。
    ///
    /// 场景① 不承载落位仪式——捕获要零摩擦，卡一律裸存为 Inbox，
    /// 落位（挂到哪张卡、为什么）留给场景③ 写作窗的「落位」去做。
    fn confirm_capture(&mut self, window: &mut Window, cx: &mut App) {
        let Some(draft) = self.capture.take() else {
            return;
        };
        let note = self.capture_note_state.read(cx).value().to_string();
        let note = note.trim().to_string();
        let now = Utc::now();
        let id = NoteId::Timestamp(now.format("%Y%m%d%H%M%S").to_string());

        let is_shot = draft.media_dib.is_some();
        // 截图：把剪贴板 DIB 落盘为 BMP，路径记进出处。
        let mut media_path = None;
        if let Some(dib) = &draft.media_dib {
            let raw_dir = self
                .cards_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .join("_raw")
                .join(id.to_string());
            let _ = std::fs::create_dir_all(&raw_dir);
            let _ = std::fs::write(raw_dir.join("shot.bmp"), dib_to_bmp_bytes(dib));
            media_path = Some(raw_dir.join("shot.bmp").to_string_lossy().to_string());
        }
        let source_kind = if is_shot {
            SourceKind::ImageOcr
        } else {
            SourceKind::Selection
        };
        let kind = if is_shot {
            CardKind::Source
        } else {
            CardKind::Fleeting
        };
        let title = if draft.got_text {
            capture_title(&draft.quote)
        } else {
            "截图捕获".to_string()
        };

        let mut card = Card::new(
            id.clone(),
            kind,
            title,
            Provenance {
                source_kind,
                title: draft.window_title.clone(),
                url: None,
                app: draft.app.clone(),
                window: draft.window_title.clone(),
                location: draft.location.clone(),
                media_path,
                captured_at: draft.captured_at,
            },
            now,
        );
        card.status = CardStatus::Inbox;
        if draft.got_text {
            card.blocks.push(Block::quote(draft.quote.clone(), id.clone()));
        }
        if !note.is_empty() {
            // 自己的话原样入卡——zettelkasten 笔记未必是问题，不加前缀。
            card.blocks.push(Block::text(note));
        }
        if is_shot {
            if let Some(p) = &card.provenance.media_path {
                card.blocks.push(Block::text(format!("截图已存：{}", p)));
            }
        }

        self.cards.insert(0, card);
        self.selected = Some(0);
        self.persist_cards();
        // 写入的瞬间：一道流光顺线扫过——这张卡进了线的另一侧。
        platform::pulse_edge_breath(0);
        self.capture_note_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        if let Some(id) = self.current().map(|c| c.id.clone()) {
            self.record_visit(id);
        }
        self.notify_self(cx);
    }

    /// 出手回链：打开选择器（AI 叫它「连接到」）。
    fn open_connect(&mut self, cx: &mut App) {
        self.connect = Some(ConnectPicker {});
        self.notify_self(cx);
    }

    /// 取消出手回链。
    fn cancel_connect(&mut self, window: &mut Window, cx: &mut App) {
        self.connect = None;
        self.connect_query_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.notify_self(cx);
    }

    /// 确认落位：给当前卡建一条到 `to` 的边（对方自动获得回链，由 `inlinks_of` 派生）。
    ///
    /// 裸链拦截：说不出「为什么」就不建边——理由落进 `Link.why`，
    /// 而不是事后清理一堆没有语义的连接。
    fn connect_to(
        &mut self,
        to: NoteId,
        rel: RelationKind,
        why: String,
        window: &mut Window,
        cx: &mut App,
    ) {
        let why = why.trim().to_string();
        if why.is_empty() {
            // 不说为什么 → 停在原处，选择器继续开着等那句话。
            self.notify_self(cx);
            return;
        }
        // 只认写作窗里那张纸：主窗是「里侧」的容器，挂靠以正在写的那张为准。
        let Some(from) = self.write_card.clone().or_else(|| self.current().map(|c| c.id.clone())) else {
            return;
        };
        if from == to {
            return;
        }
        if let Some(idx) = self.cards.iter().position(|c| c.id == from) {
            let mut card = self.cards[idx].clone();
            card.links.push(Link {
                to: to.clone(),
                rel,
                why: Some(why),
            });
            card.updated = Utc::now();
            // 挂了爹就不再是无处安放的待处理：进「整理中」。
            if card.status == CardStatus::Inbox {
                card.status = CardStatus::Organizing;
            }
            self.cards[idx] = card;
            self.persist_cards();
        }
        self.cancel_connect(window, cx);
    }

    /// 卡片库落盘（单文件整体覆写）。失败静默——MVP 不阻断交互。
    fn persist_cards(&self) {
        let _ = save_cards(&self.cards_path, &self.cards);
        // 待落位的存量决定屏幕右缘那道缝要不要喘气。
        let n = self.pending().len();
        let intensity = if n == 0 {
            0
        } else {
            (96 + n * 24).min(255) as u8
        };
        platform::set_edge_intensity(intensity);
    }
}

/// 悬浮捕捉卡（阅读场景）：独立小窗的根视图。
///
/// 窗口属性由 `open_capture` 决定——`WindowKind::PopUp`（置顶、不进任务栏）+
/// `focus: true`（出现即抢焦点，可直接打字）+ `window_background: Transparent`
/// （偏虚）。点按钮 / Esc 走 AppState 的确认/取消，并顺手 `window.remove_window()` 自关。
struct CaptureCardView {
    state: gpui::Entity<AppState>,
    /// 仅首次渲染时把焦点交给笔记输入框，避免每次重渲染都抢焦点。
    focused_once: bool,
}

impl Render for CaptureCardView {
    fn render(
        &mut self,
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        // 出现即聚焦「自己的话」输入框——捕捉框本就是当下注意力所在。
        // 聚焦需可变借用 cx，必须放在任何不可变借用（theme / state）之前，避免借用冲突。
        let input = self.state.read(cx).capture_note_state.clone();
        if !self.focused_once {
            cx.focus_view(&input, window);
            self.focused_once = true;
        }

        let theme = cx.theme();
        let state = self.state.read(cx);
        let state_entity = self.state.clone();

        // Esc = 取消捕捉（与主窗口语义一致）。
        let esc_entity = state_entity.clone();
        // 根透明：窗口本体透明，只让内部柔面显形，营造「偏虚」感。
        v_flex()
            .size_full()
            .text_color(theme.foreground)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "Escape" {
                    esc_entity.update(cx, |s, cx| {
                        s.cancel_capture(window, cx);
                        s.strip_window = None;
                        cx.notify();
                    });
                    window.remove_window();
                }
            })
            .when_some(state.capture.as_ref(), |this, draft| {
                this.child(capture_card_content(draft, &state, &state_entity, cx, true).size_full())
            })
    }
}

/// 卡身：一张卡的全幅展开态。滚动区内居中，行宽 ≤700px。

/// 写作页：当前卡的多行写作态。
/// 同一张卡从「阅读态」变形为「写作态」——界面连续统上的一次态变；



/// 呼吸线吸入条：⌥⇧C / ⌥⇧X 捕到内容后，窗口中央浮现一张小纸条——

/// 捕捉卡内容（纸条本体）。
///
/// 两处复用：
/// - 主窗口内的 overlay（`floating = false`，桌面压暗衬托）；
/// - 阅读场景的独立悬浮小窗（`floating = true`，`WindowKind::PopUp` + 透明 + 抢焦点，
///   偏虚柔面锚定在选区旁，点「存为菩提 / 挂到 / 取消」后顺手把悬浮窗关掉）。
fn capture_card_content(
    draft: &CaptureDraft,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
    floating: bool,
) -> Div {
    let theme = cx.theme();
    let ink = cinnabar(theme);
    let entity_save = state_entity.clone();
    let entity_cancel = state_entity.clone();
    let mut provenance_parts: Vec<String> = Vec::new();
    if let Some(app) = &draft.app {
        provenance_parts.push(app.clone());
    }
    if let Some(title) = &draft.window_title {
        provenance_parts.push(title.clone());
    }
    provenance_parts.push(draft.captured_at.format("%H:%M:%S").to_string());
    if draft.location.is_some() {
        provenance_parts.push("含出处坐标".to_string());
    }

    // 捕到的原文：压暗两档衬在上方（也只是文字，不给框）。
    // 它同时是这张浮动卡的把手——不是你的字的地方，就是框：按住就能拖走。
    let quote_block = div()
        .id("capture-quote-grip")
        .when(draft.got_text, |this| {
            this.child(
                div()
                    .font_family(READING_FONT)
                    .text_sm()
                    .line_height(rems(1.6))
                    .text_color(theme.muted_foreground)
                    .max_h(px(56.))
                    .overflow_y_scrollbar()
                    .child(draft.quote.clone()),
            )
        })
        .when(!draft.got_text && draft.media_dib.is_some(), |this| {
            this.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("截图已捕获——将落盘为来源卡"),
            )
        })
        .when(!draft.got_text && draft.media_dib.is_none(), |this| {
            this.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("没捕到新文字——先在源界面选中文字，再按 ⌥⇧C"),
            )
        })
        // 把手①：原文区。整张卡只有它不是你的字，按住即拖（光标变成张开的爪）。
        .when(floating, |this| {
            this.cursor(CursorStyle::OpenHand).on_mouse_down(
                MouseButton::Left,
                |_, _, _| {
                    platform::begin_window_drag_at_cursor();
                },
            )
        });

    // 出口：只有两个词——「存」（落进边缘光条）与「弃」。
    // 场景① 不承载落位仪式：捕获要零摩擦，落位在离开光条时（写作窗的「落位」）完成。
    let footer = h_flex()
        .gap_3()
        .child(
            div()
                .id("capture-save-word")
                .text_xs()
                .text_color(ink)
                .cursor(CursorStyle::PointingHand)
                .child("存 ⏎")
                .on_click(move |_, window, cx| {
                    entity_save.update(cx, |s, cx| {
                        s.confirm_capture(window, cx);
                        s.strip_window = None;
                        cx.notify();
                    });
                    if floating {
                        window.remove_window();
                    }
                }),
        )
        .child(
            div()
                .id("capture-drop-word")
                .text_xs()
                .text_color(theme.muted_foreground)
                .cursor(CursorStyle::PointingHand)
                .child("弃 Esc")
                .on_click(move |_, window, cx| {
                    entity_cancel.update(cx, |s, cx| {
                        s.cancel_capture(window, cx);
                        s.strip_window = None;
                        cx.notify();
                    });
                    if floating {
                        window.remove_window();
                    }
                }),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("capture-provenance-grip")
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(provenance_parts.join(" · "))
                // 把手②：出处行。卡的天头地脚都说得通——夹在中间的字才是你的。
                .when(floating, |this| {
                    this.cursor(CursorStyle::OpenHand).on_mouse_down(
                        MouseButton::Left,
                        |_, _, _| {
                            platform::begin_window_drag_at_cursor();
                        },
                    )
                }),
        );

    // 自己的话：透明、无边框、只有文字（场景① 的全部 chrome 就是这些字）。
    let note_input = Textarea::new(&state.capture_note_state)
        .w_full()
        .min_h(px(64.))
        .max_h(px(200.))
        .font_family(READING_FONT)
        .text_base()
        .line_height(rems(1.7))
        .bg(gpui::transparent_black())
        .border(px(0.));

    // 场景①：整窗只有文字——没有卡壳、没有刊头、没有按钮框。
    // 捕到的原文压暗两档衬在上方，正在写的话是唯一亮着的字。
    v_flex()
        .size_full()
        .gap(px(10.))
        .px(px(10.))
        .py(px(8.))
        .child(quote_block)
        .child(note_input)
        .child(footer)
}

/// 出手回链选择器：覆盖在当前卡之上，筛选目标卡 + 选关系即建边。
fn render_connect_picker(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let entity_cancel = state_entity.clone();
    let q = state.connect_query_state.read(cx).value().to_string();
    let ql = q.to_lowercase();
    let current_id = state.current().map(|c| c.id.clone());
    let candidates: Vec<(NoteId, String)> = state
        .cards
        .iter()
        .filter(|c| c.kind.is_stored())
        .filter(|c| Some(&c.id) != current_id.as_ref())
        .filter(|c| {
            ql.is_empty()
                || c.title.to_lowercase().contains(&ql)
                || c.id.to_string().to_lowercase().contains(&ql)
        })
        .take(20)
        .map(|c| (c.id.clone(), c.title.clone()))
        .collect();

    div()
        .absolute()
        .size_full()
        .bg(gpui::black().opacity(0.35))
        .flex()
        .items_center()
        .justify_center()
        .child(
            v_flex()
                .w_full()
                .max_w(px(560.))
                .mx_6()
                .max_h(px(560.))
                .p_6()
                .gap_3()
                .rounded(px(10.))
                .border_1()
                .border_color(theme.border)
                .bg(theme.popover) // 浮在纸卡上的选择器：同纸面，靠投影分层
                .shadow_md()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("出手回链 · 连接到"),
                        )
                        .child(
                            div()
                                .id("connect-cancel")
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .cursor(CursorStyle::PointingHand)
                                .child("取消")
                                .on_click(move |_, window, cx| {
                                    entity_cancel.update(cx, |s, cx| {
                                        s.cancel_connect(window, cx);
                                        cx.notify();
                                    });
                                }),
                        ),
                )
                .child(Input::new(&state.connect_query_state).id("connect-query").w_full())
                .child(
                    Input::new(&state.connect_why_state)
                        .id("connect-why")
                        .w_full(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .gap_1()
                                .children(candidates.into_iter().enumerate().map(|(i, (id, title))| {
                                    let cid = id.clone();
                                    let entity = state_entity.clone();
                                    let entity2 = state_entity.clone();
                                    let entity3 = state_entity.clone();
                                    h_flex()
                                        .id(format!("connect-cand-{}-{}", i, short_id(&cid)))
                                        .items_center()
                                        .justify_between()
                                        .gap_2()
                                        .p_2()
                                        .rounded(px(4.))
                                        .hover(|this| this.bg(theme.muted))
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .text_color(theme.foreground)
                                                        .child(title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(MONO_FONT)
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(short_id(&cid)),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .gap_1()
                                                .child(relation_button(
                                                    &entity,
                                                    &cid,
                                                    RelationKind::Support,
                                                    "支持",
                                                ))
                                                .child(relation_button(
                                                    &entity2,
                                                    &cid,
                                                    RelationKind::Refute,
                                                    "反驳",
                                                ))
                                                .child(relation_button(
                                                    &entity3,
                                                    &cid,
                                                    RelationKind::Extend,
                                                    "延伸",
                                                )),
                                        )
                                })),
                        ),
                ),
        )
}

/// 出手回链选择器里的一条关系按钮：点它即对当前卡建一条该语义的边。
fn relation_button(
    entity: &gpui::Entity<AppState>,
    to: &NoteId,
    rel: RelationKind,
    label: &'static str,
) -> impl gpui::IntoElement {
    let to = to.clone();
    let entity = entity.clone();
    Button::new(format!("rel-{}-{}", label, short_id(&to)))
        .ghost()
        .label(label)
        .on_click(move |_, window, cx| {
            entity.update(cx, |state, cx| {
                let why = state.connect_why_state.read(cx).value().to_string();
                state.connect_to(to.clone(), rel, why, window, cx);
                cx.notify();
            });
        })
}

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

/// 品牌标记：「一叠卡片」。
fn render_logo_mark(cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    svg()
        .path("logo/logo-mark-bare.svg")
        .text_color(theme.foreground)
        .size(px(24.))
        .flex_shrink_0()
}

/// 卡脚：前后张导航（环形序列是兜底路径，主路径是卡身里的顺链摸瓜）。

/// 卡片唯一坐标的短形式（取尾部 4 位，卡头 / 卡脚 / 卡身共用）。
fn short_id(id: &NoteId) -> String {
    let s = id.to_string();
    let tail = &s[s.len().saturating_sub(4)..];
    format!("#{}", tail)
}

/// 书脊颜色：**色相 = 状态**（待处理朱砂 / 整理中琥珀 / 已连接蓝 / 已归档灰），
/// **明度 = 新鲜度**（越新越亮、越沉越暗）——两个通道各编码一个维度，一眼看出
/// 「哪本是新的、哪本待处理」。
fn spine_color(status: CardStatus, freshness: f32, theme: &Theme) -> Hsla {
    let base = match status {
        CardStatus::Inbox => theme.danger,
        CardStatus::Organizing => theme.warning,
        CardStatus::Linked => theme.info,
        CardStatus::Archived => theme.muted_foreground,
    };
    Hsla {
        l: (base.l * (0.5 + 0.5 * freshness.clamp(0., 1.))).min(1.),
        ..base
    }
}

/// 新鲜度 0..1：今天收的 = 1，30 天以上 = 0。
fn freshness(created: DateTime<Utc>) -> f32 {
    let days = (Utc::now() - created).num_days().max(0) as f32;
    (1. - days / 30.).clamp(0., 1.)
}

/// 朱砂：主题里映射在 danger 位——只用于待处理提醒、引线与链接。
fn cinnabar(theme: &Theme) -> Hsla {
    theme.danger
}

/// 书桌底色：比界面卡更深一档的桌面。三个表面由此拉开层次——
/// 纸卡（popover，最亮）浮在界面卡（background）上，界面卡摆在书桌（最暗）上；
/// 否则暗色下界面卡与书桌融成一片黑，读不出「卡上有卡」。
fn desk_color(theme: &Theme) -> Hsla {
    let factor = match theme.mode {
        ThemeMode::Dark => 0.55,
        ThemeMode::Light => 0.92,
    };
    Hsla {
        l: (theme.background.l * factor).min(1.),
        ..theme.background
    }
}

/// 应用自有资产源：品牌标记 SVG + gpui-kit 全量图标目录的链接。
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

/// 启用「纸上工作台」主题。
fn apply_empty_notes_theme(cx: &mut App) {
    const THEME_JSON: &str = include_str!("../themes/emptynotes.json");

    if let Err(err) = ThemeRegistry::global_mut(cx).load_themes_from_str(THEME_JSON) {
        eprintln!("[EmptyNotes] 主题加载失败，回退默认主题: {err}");
        return;
    }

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
        Theme::change(ThemeMode::Light, None, cx);
        Theme::sync_system_appearance(None, cx);
    }
}

fn main() {
    gpui_kit::application()
        .with_assets(AppAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            apply_empty_notes_theme(cx);

            let cards_path = PathBuf::from("data/cards.json");
            let capture_signal = Arc::new(Mutex::new(None));
            // 点屏幕右缘那道缝 → 拉开线的另一侧（开窗在轮询里做，这里只发信号）。
            let inner_signal = Arc::new(Mutex::new(false));

            // 屏幕右缘的细线：常驻的一道缝，有待落位的卡时泛光呼吸。
            platform::spawn_edge_thread({
                let signal = Arc::clone(&inner_signal);
                move || {
                    *signal.lock().unwrap() = true;
                }
            });

            // 全局热键 ⌥⇧C：命中即模拟 Ctrl+C 复制前台选区，连同出处线索写进共享槽。
            // 命中后**不**把主窗口拉到前台——阅读场景由边缘呼吸线作答。
            platform::spawn_capture_hotkey({
                let signal = Arc::clone(&capture_signal);
                move |captured| {
                    *signal.lock().unwrap() = Some(CaptureDraft::from(captured));
                }
            });
            // 截图热键 ⌥⇧X：剪贴板有图即存为截图卡（best-effort）。
            platform::spawn_screenshot_hotkey({
                let signal = Arc::clone(&capture_signal);
                move |captured| {
                    *signal.lock().unwrap() = Some(CaptureDraft::from(captured));
                }
            });

            // 「里侧」的尺寸：一只手掌大小的册子，不是一块占满屏幕的工作台。
            let inner_size = size(px(680.), px(560.));
            let display = cx
                .displays()
                .first()
                .map(|d| d.bounds())
                .unwrap_or_else(|| Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(1920.), px(1080.)),
                });
            let inner_origin = point(
                display.origin.x
                    + ((display.size.width - inner_size.width) / 2.).max(px(0.)),
                display.origin.y
                    + ((display.size.height - inner_size.height) / 2.).max(px(0.)),
            );
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(Bounds {
                        origin: inner_origin,
                        size: inner_size,
                    })),
                    titlebar: Some(TitlebarOptions {
                        title: Some("无相笔记".into()),
                        appears_transparent: true,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |window, cx| {
                    let state = cx.new(|cx| {
                        AppState::new(
                            window,
                            cx,
                            &cards_path,
                            Arc::clone(&capture_signal),
                            Arc::clone(&inner_signal),
                        )
                    });
                    let weak = state.downgrade();
                    state.update(cx, |s, _| s.bind(weak));
                    // 开机即是「里侧」：线的另一边摊开着，卡片都在里面。
                    cx.new(|cx| InnerView::new(state.clone(), cx))
                },
            )
            .expect("failed to open EmptyNotes window");
        });
}
