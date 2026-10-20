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
//! - **捕捉层（F3）**：任意界面选中文字 → ⌥⇧C → 模拟复制 + 读剪贴板 +
//!   前台窗口标题 → 主窗口浮现「呼吸线吸入条」→ 存为菩提（Fleeting 卡并落盘），
//!   或挂到当前卡；⌥⇧X 读剪贴板图像 → 落盘为截图卡。应用找你，不是你找应用。
//! - 导航 = 顺链摸瓜（卡身连接区芯片可点）→ 历史轨迹（上一步/下一步）→
//!   （F4）登记册 →（F5）重映 → 全文搜索。
//! - （F2 留肉）出手回链：卡身「＋连接」打开选择器，点目标卡 + 关系即建边（对方自动获得回链）。
//!
//! 组件来自 gpui-kit 0.7.3（StatusBar / Button / Tag / Input）；卡身由
//! `ui::card_view::CardView` 渲染；Win32 平台能力（窗口拖拽 / 全局热键）在 `platform`。

mod platform;

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::{
    point, px, size, App, Bounds, Div, FontWeight, Hsla, InteractiveElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Render, Stateful,
    TitlebarOptions, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
};
use gpui_kit::*;
use gpui_kit::base::Disableable;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::status_bar::StatusBar;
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
use emptynotes::storage::json::feed::{load_feed_state, save_feed_state, FeedState};
use emptynotes::ui::card_view::{CardView, InLink, OnJump};

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 元信息等宽字体：ID / 日期 / 出处——索引卡打字机质感（v3 品味动作②）。
const MONO_FONT: &str = "Consolas";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;
/// 登记册每词稀疏挂载上限（卢曼原样：每词只记几条卡号）。
const REGISTRY_CAP: usize = 6;
/// 今日重映推送条数。
const FEED_COUNT: usize = 3;
/// 屏幕边缘呼吸线：静默吸气成功后的呼吸时长（ms）。
const EDGE_BREATH_MS: u64 = 4000;
/// 按了热键但没选中内容时的轻呼吸时长（ms）——只示意「听到了」，不造空卡。
const EDGE_BREATH_EMPTY_MS: u64 = 1200;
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
    /// 捕捉发生时前台是不是 EmptyNotes 自己（决定「纸条」还是「静默吸气」）。
    we_are_foreground: bool,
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
            we_are_foreground: c.we_are_foreground,
            anchor: c.anchor,
        }
    }
}

/// 视图模式：一张卡即界面，但界面连续统上还有两类「卡状表面」——整理台与重映。
#[derive(Clone, Copy, PartialEq)]
enum ViewMode {
    /// 当前展开的卡片（L4）。
    Card,
    /// （F4）整理台：卡网格 + 关键词稀疏索引，本身即整理界面（L5）。
    Registry,
    /// （F5）重映：今日随机重现的旧卡 / 未出手卡。
    Feed,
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

/// 开一张独立悬浮卡窗：纸卡从书桌上「拖出来」之后的落点。
/// 开窗约束同捕捉卡——`open_window` 内部同步 draw，必须在实体更新之外调用
/// （这里由轮询循环在 `update_window` 闭包里调，实体借用已释放）。
fn open_popout_card(
    state_entity: &gpui::Entity<AppState>,
    card_id: &NoteId,
    origin_screen: gpui::Point<Pixels>,
    cx: &mut App,
) -> Option<gpui::WindowHandle<gpui_kit::base::Root>> {
    let card_id = card_id.clone();
    let card = state_entity
        .read(cx)
        .cards
        .iter()
        .find(|c| c.id == card_id)?
        .clone();
    let card_size = size(px(520.), px(420.));
    let display = cx
        .displays()
        .first()
        .map(|d| d.bounds())
        .unwrap_or_else(|| Bounds {
            origin: point(px(0.), px(0.)),
            size: size(px(1920.), px(1080.)),
        });
    // 落点夹进主显示器，防止窗飘到屏幕外。
    let origin = point(
        origin_screen
            .x
            .max(display.origin.x)
            .min(display.origin.x + display.size.width - card_size.width),
        origin_screen
            .y
            .max(display.origin.y)
            .min(display.origin.y + display.size.height - card_size.height),
    );
    let entity = state_entity.clone();
    // 标题带唯一短 ID：拖拽把手按标题找到本窗的 HWND（与主窗标题「无相笔记」区分开）。
    let drag_title = format!("无相浮卡·{}", short_id(&card.id));
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: card_size,
            })),
            titlebar: Some(TitlebarOptions {
                title: Some(drag_title.clone().into()),
                appears_transparent: true,
                ..Default::default()
            }),
            focus: false,           // 弹出不抢焦点：书桌上多一张纸而已
            kind: WindowKind::PopUp, // 置顶 + 不进任务栏
            is_resizable: false,
            is_minimizable: false,
            ..Default::default()
        },
        |window, cx| {
            let view = cx.new(|cx| {
                cx.observe(&entity, |_, _, cx| cx.notify()).detach();
                PopoutCardView {
                    state: entity.clone(),
                    card_id: card_id.clone(),
                    drag_title,
                }
            });
            // 根必须是 base::Root（同捕捉卡：裸视图黑底黑字）。
            cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
        },
    )
    .ok()
}

/// 独立悬浮卡窗的根视图：从书桌上拖出来的那张纸卡，自己就是一个小窗。
/// 把手行按住拖动整窗（Win32 系统移动循环）+ 收起按钮；卡身只读（编辑回主窗）。
struct PopoutCardView {
    state: gpui::Entity<AppState>,
    card_id: NoteId,
    drag_title: String,
}

impl Render for PopoutCardView {
    fn render(
        &mut self,
        _window: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let theme = cx.theme();
        let cid = self.card_id.clone();
        let state = self.state.read(cx);
        let Some(card) = state.cards.iter().find(|c| c.id == cid) else {
            // 卡已被删除：空壳（窗口留给用户点「收起」，或下次轮询清理）。
            return div().size_full();
        };
        let card = card.clone();
        let inlinks = state.inlinks_of(&card);
        let drag_title = self.drag_title.clone();
        v_flex()
            .size_full()
            .bg(desk_color(theme)) // 独立卡窗的书桌：只露一圈，同主窗桌面色
            .text_color(theme.foreground)
            .p(px(6.))
            .child(
                v_flex()
                    .flex_1()
                    .min_h_0()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(theme.border)
                    .bg(theme.popover)
                    .shadow_md()
                    .overflow_hidden()
                    // 把手行：按住拖动整窗；右侧收起。
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .px_3()
                            .py_2()
                            .child(
                                div()
                                    .id("popout-drag")
                                    .cursor(CursorStyle::OpenHand)
                                    .on_mouse_down(MouseButton::Left, move |_, _, _| {
                                        if let Some(hwnd) =
                                            platform::hwnd_by_title_contains(&drag_title)
                                        {
                                            platform::begin_window_drag_hwnd(hwnd);
                                        }
                                    })
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child(format!("{} · 按住拖动", short_id(&card.id))),
                                    ),
                            )
                            .child(
                                Button::new("popout-close")
                                    .ghost()
                                    .label("收起")
                                    .on_click(|_, window, _| window.remove_window()),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .px_4()
                            .py_3()
                            .child(CardView::full(card, inlinks, None)),
                    ),
            )
    }
}

/// 出手回链选择器状态：打开时持有筛选输入框状态。
struct ConnectPicker {}

/// 工作区状态：被渲染、被交互的单一数据源。
struct AppState {
    /// 当前工作区里的全部卡片（按创建时间倒序，最新在前）。
    cards: Vec<Card>,
    /// 卡片库落盘路径（捕捉层建卡即存）。
    cards_path: PathBuf,
    /// 选中的卡片在 `cards` 中的下标；`None` 表示一张卡都还没有。
    selected: Option<usize>,
    /// 当前视图模式（卡片 / 登记册 / 重映）。
    view: ViewMode,
    /// 历史轨迹：访问过的卡 ID（旧→新），用于上一步/下一步。
    history: Vec<NoteId>,
    /// 历史游标：指向当前所在的轨迹位置（len-1 = 最新）。
    history_cursor: usize,
    /// 呼吸线吸入条草稿；`Some` = 条正在显示。
    capture: Option<CaptureDraft>,
    /// 呼吸相位：捕捉条显示时在 0/1 间周期翻转，驱动呼吸线动画。
    breath: bool,
    /// 出手回链选择器；`Some` = 打开中。
    connect: Option<ConnectPicker>,
    /// 选择器筛选输入框状态。
    connect_query_state: gpui::Entity<InputState>,
    /// feed（重映）运行状态。
    feed_state: FeedState,
    /// feed 状态落盘路径。
    feed_state_path: PathBuf,
    /// 「写一句自己的话 / 连接（可选）」输入框状态。
    capture_question_state: gpui::Entity<InputState>,
    /// 落卡仪式：「为什么挂到它」——一句话理由，落进 `Link.why`。
    /// 挂靠时必填：裸链（只连不说为什么）在创建时就被拦住（F3 纪律前移）。
    capture_why_state: gpui::Entity<InputState>,
    /// 落卡仪式的落点：true = 挂到当前卡（延伸边），false = 另起一张（新根）。
    capture_attach: bool,
    /// 整理台搜索框（按标题 / 正文 / 出处实时过滤）。
    registry_query_state: gpui::Entity<InputState>,
    /// 阅读场景的悬浮捕捉卡窗口（`WindowKind::PopUp`，不抢焦点）。None = 未开。
    strip_window: Option<gpui::WindowHandle<gpui_kit::base::Root>>,
    /// 待处理三问轮播的当前位置（游戏加载提示式，约 2.4s 换一句）。
    tip_index: usize,
    /// 写作态：当前卡进入长文写作页（多行编辑器），非阅读态。
    writing: bool,
    /// 写作态的多行编辑器状态；仅在 `writing == true` 时持有。
    write_state: Option<gpui::Entity<TextareaState>>,
    /// 写作态的标题输入（一卡一念：标题就是一个想法）。
    write_title_state: Option<gpui::Entity<InputState>>,
    /// 纸卡拖拽进行中：Some = 正在书桌上拖当前卡。
    card_drag: Option<CardDrag>,
    /// 每张卡的摆放偏移（相对居中位的 margin 偏移，会话级）——纸卡拖到哪就停在哪。
    /// 键用 ID 字符串：NoteId 未派生 Hash。
    card_offsets: HashMap<String, (Pixels, Pixels)>,
    /// 拖出主窗释放 → 弹独立悬浮卡（意图：开窗必须在实体更新之外）。
    popout: Option<(NoteId, gpui::Point<Pixels>)>,
    /// 已弹出的独立悬浮卡窗句柄。
    popout_windows: Vec<gpui::WindowHandle<gpui_kit::base::Root>>,
    /// 自身实体句柄（弱引用），用于方法内部触发重渲染通知。
    entity: Option<gpui::WeakEntity<AppState>>,
}

/// 一次纸卡拖拽会话：只有位移超过阈值才算拖（区分「点击芯片/按钮」与「拖卡」）。
struct CardDrag {
    card_id: NoteId,
    last_cursor: gpui::Point<Pixels>,
    moved: bool,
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

        let capture_question_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("写一句自己的话 / 连接（可选）"));
        let capture_why_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("为什么挂到它（一句话，必填）"));
        let registry_query_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("筛选：标题 / 正文 / 出处…"));

        // InputState 只通知自己，依赖它的视图（整理台网格 / 出手回链候选 / 落卡 why 校验）
        // 不会重渲染——把输入变化转发成 AppState 的通知，筛选才是实时的。
        cx.observe(&registry_query_state, |_, _, cx| cx.notify())
            .detach();
        cx.observe(&capture_why_state, |_, _, cx| cx.notify())
            .detach();
        let connect_query_state =
            cx.new(|cx| InputState::new(window, cx).placeholder("筛选卡片…"));
        cx.observe(&connect_query_state, |_, _, cx| cx.notify())
            .detach();

        let feed_state_path = cards_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join("feed_state.json");
        let feed_state = load_feed_state(&feed_state_path);

        let mut state = Self {
            cards,
            cards_path: cards_path.to_path_buf(),
            // 开机即一张卡：没有货架可挑，第一张就是最新收入的那张。
            selected: None,
            view: ViewMode::Card,
            history: Vec::new(),
            history_cursor: 0,
            capture: None,
            breath: false,
            connect: None,
            connect_query_state,
            feed_state,
            feed_state_path,
            capture_question_state,
            capture_why_state,
            // 默认「挂到当前卡」：顺着读的脉络落卡是卢曼式姿态；没有当前卡时自然是新根。
            capture_attach: true,
            registry_query_state,
            strip_window: None,
            tip_index: 0,
            writing: false,
            write_state: None,
            write_title_state: None,
            card_drag: None,
            card_offsets: HashMap::new(),
            popout: None,
            popout_windows: Vec::new(),
            entity: None,
        };

        // 每天首次启动 → 自动进入重映（PRD §5.4）。
        if state.feed_state.last_date != today() {
            state.view = ViewMode::Feed;
            state.compute_feed(window, cx);
        } else if let Some(id) = state.current().map(|c| c.id.clone()) {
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
                    // 拖出主窗释放 → 弹一张独立悬浮卡（开窗在实体更新之外，同捕捉卡）。
                    if ticks % 2 == 0 {
                        let _ = cx.update_window(wnd, |_, _, cx| {
                            if let Some(state) = this.upgrade() {
                                let pop = state.update(cx, |s, _| s.popout.take());
                                if let Some((id, origin)) = pop {
                                    if let Some(h) = open_popout_card(&state, &id, origin, cx) {
                                        state.update(cx, |s, _| s.popout_windows.push(h));
                                    }
                                }
                            }
                        });
                    }
                    // 待处理三问轮播（游戏加载提示式）：约 2.4s 换一句，
                    // 只在当前卡真的显示着三问时才值得打扰一次渲染。
                    if ticks % 20 == 0 {
                        let _ = cx.update_window(wnd, |_, _, cx| {
                            if let Some(state) = this.upgrade() {
                                state.update(cx, |state, cx| {
                                    let pending_visible = state
                                        .current()
                                        .map(|c| {
                                            matches!(
                                                c.status,
                                                CardStatus::Inbox | CardStatus::Organizing
                                            )
                                        })
                                        .unwrap_or(false);
                                    if pending_visible {
                                        state.tip_index = state.tip_index.wrapping_add(1);
                                        cx.notify();
                                    }
                                });
                            }
                        });
                    }
                    // 呼吸线动画 + 悬浮捕捉卡超时自动存盘。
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
                                        // 悬浮卡开了 15 秒还没确认 → 自动裸存（未经仪式，进待处理等重映）。
                                        state.confirm_capture(None, window, cx);
                                        let handle = state.strip_window.take();
                                        cx.notify();
                                        Some(handle)
                                    } else {
                                        if state.capture.is_some() {
                                            state.breath = !state.breath;
                                            cx.notify();
                                        }
                                        None
                                    }
                                });
                                // ② 关窗与呼吸提示：实体更新之外。
                                if let Some(handle) = to_close.flatten() {
                                    handle.update(cx, |_, w, _| w.remove_window()).ok();
                                    platform::pulse_edge_breath(EDGE_BREATH_MS);
                                }
                            }
                        });
                    }
                }
            }
        })
        .detach();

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

    /// 跳到指定卡：切回卡片视图、关掉选择器、记录历史。
    fn jump_to(&mut self, id: &NoteId, cx: &mut App) {
        if let Some(idx) = self.cards.iter().position(|c| &c.id == id) {
            self.view = ViewMode::Card;
            self.connect = None;
            self.selected = Some(idx);
            self.record_visit(id.clone());
            self.notify_self(cx);
        }
    }

    // ─────────────────── 写作态（Permanent 卡的长文写作页） ───────────────────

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

    /// 手动建卡：不靠 ⌥⇧C 也能开一张新纸——空卡落盘并直接进入写作态。
    /// 出处记为「手记」（无外部来源），类型 Permanent：写出来的东西就是成品，不是种子。
    fn new_card(&mut self, window: &mut Window, cx: &mut App) {
        let now = Utc::now();
        let id = NoteId::Timestamp(now.format("%Y%m%d%H%M%S").to_string());
        let card = Card::new(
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
        self.cards.insert(0, card);
        self.selected = Some(0);
        self.view = ViewMode::Card;
        self.persist_cards();
        self.enter_writing(window, cx);
        if let Some(id) = self.current().map(|c| c.id.clone()) {
            self.record_visit(id);
        }
    }

    /// 推进卡片状态（呼吸：Inbox → Organizing → Linked → Archived → Inbox 循环）。
    fn cycle_status(&mut self, cx: &mut App) {
        let Some(idx) = self.selected else {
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
        let Some(card) = self.current().cloned() else {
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
        if let (Some(ta), Some(title_state), Some(idx)) = (
            self.write_state.take(),
            self.write_title_state.take(),
            self.selected,
        ) {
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
        self.notify_self(cx);
    }

    /// 写作态开关：在「阅读一张卡」与「写这张卡」之间变形。
    fn toggle_writing(&mut self, window: &mut Window, cx: &mut App) {
        if self.writing {
            self.exit_writing(true, window, cx);
        } else {
            self.enter_writing(window, cx);
        }
    }

    // ─────────────────── 纸卡拖拽（书桌上把卡片拖来拖去 / 拖出窗外弹独立卡） ───────────────────

    /// 按下卡片：开始一次潜在拖拽（是否真拖由移动阈值决定，不干扰芯片/按钮点击）。
    fn begin_card_drag(&mut self, id: &NoteId, cursor: gpui::Point<Pixels>) {
        if self.view == ViewMode::Card && self.current().map(|c| c.id.clone()) == Some(id.clone())
        {
            self.card_drag = Some(CardDrag {
                card_id: id.clone(),
                last_cursor: cursor,
                moved: false,
            });
        }
    }

    /// 拖动中：位移超阈值才算拖，累计到该卡的摆放偏移上。返回是否需要重渲染。
    fn drag_card_to(&mut self, cursor: gpui::Point<Pixels>) -> bool {
        let Some(d) = self.card_drag.as_mut() else {
            return false;
        };
        let dx = cursor.x - d.last_cursor.x;
        let dy = cursor.y - d.last_cursor.y;
        d.last_cursor = cursor;
        if !d.moved && dx.abs() < px(3.) && dy.abs() < px(3.) {
            return false; // 微动不算拖：保住芯片 / 按钮的点击语义
        }
        d.moved = true;
        let off = self
            .card_offsets
            .entry(d.card_id.to_string())
            .or_insert((px(0.), px(0.)));
        off.0 += dx;
        off.1 += dy;
        true
    }

    /// 松手：拖出主窗视口 → 记弹独立悬浮卡的意图（开窗在轮询循环里做）。
    /// 返回是否需要重渲染。
    fn end_card_drag(&mut self, cursor: gpui::Point<Pixels>, window: &mut Window) -> bool {
        let Some(d) = self.card_drag.take() else {
            return false;
        };
        if !d.moved {
            return false;
        }
        let vp = window.viewport_size();
        let inside =
            cursor.x >= px(0.) && cursor.y >= px(0.) && cursor.x <= vp.width && cursor.y <= vp.height;
        if !inside {
            // 视口坐标 → 屏幕坐标：窗口原点 + 视口内位移
            if let WindowBounds::Windowed(b) = window.window_bounds() {
                let screen = point(b.origin.x + cursor.x, b.origin.y + cursor.y);
                self.popout = Some((d.card_id.clone(), screen));
                // 主窗里这张卡回到居中位（它已「独立」出去了）
                self.card_offsets.remove(&d.card_id.to_string());
                return true;
            }
        }
        true
    }

    /// 历史轨迹：上一步（游标左移）。
    fn go_back(&mut self) {
        if self.history_cursor > 0 {
            self.history_cursor -= 1;
            let id = self.history[self.history_cursor].clone();
            if let Some(idx) = self.cards.iter().position(|c| c.id == id) {
                self.selected = Some(idx);
                self.view = ViewMode::Card;
            }
        }
    }

    /// 历史轨迹：下一步（游标右移）。
    fn go_forward(&mut self) {
        if self.history_cursor + 1 < self.history.len() {
            self.history_cursor += 1;
            let id = self.history[self.history_cursor].clone();
            if let Some(idx) = self.cards.iter().position(|c| c.id == id) {
                self.selected = Some(idx);
                self.view = ViewMode::Card;
            }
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
            platform::pulse_edge_breath(EDGE_BREATH_EMPTY_MS);
            cx.notify();
            return CaptureAction::Close(close_old);
        }
        self.capture = Some(draft);
        cx.notify();
        // 用户就在应用里 → 纸条走主窗口 overlay，不另开窗；阅读场景 → 开悬浮卡。
        if self
            .capture
            .as_ref()
            .map(|d| d.we_are_foreground)
            .unwrap_or(false)
        {
            CaptureAction::Close(close_old)
        } else {
            CaptureAction::OpenCard { close_old }
        }
    }


    /// 取消捕捉：丢弃草稿，清空输入。
    fn cancel_capture(&mut self, window: &mut Window, cx: &mut App) {
        self.capture = None;
        self.capture_attach = true;
        self.capture_question_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.capture_why_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 确认捕捉：建一张卡（菩提的种子）并落盘。
    ///
    /// 落卡仪式：先定落点（挂到当前卡 / 另起一张），挂靠时必须说一句「为什么」——
    /// 空理由的裸链在创建时就被拦住，而不是事后清理。
    /// `attach` = 落点：`Some(true)` 挂到当前卡、`Some(false)` 另起一张、
    /// `None` = 未经过仪式的自动落卡（悬浮卡超时）→ 强制裸存，进待处理等重映推回。
    fn confirm_capture(&mut self, attach: Option<bool>, window: &mut Window, cx: &mut App) {
        let Some(draft) = self.capture.take() else {
            return;
        };
        let question = self.capture_question_state.read(cx).value().to_string();
        let question = question.trim().to_string();
        let why_raw = self.capture_why_state.read(cx).value().to_string();
        let why = why_raw.trim().to_string();
        let attach = match attach {
            // 只有真有当前卡才谈得上挂靠；否则自然落为新根。
            Some(true) => self.current().is_some(),
            Some(false) => false,
            None => false,
        };
        // 裸链拦截：挂靠却说不出为什么 → 不落卡，回到纸条继续写。
        if attach && why.is_empty() {
            self.notify_self(cx);
            return;
        }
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
        if !question.is_empty() {
            // 自己的话原样入卡——zettelkasten 笔记未必是问题，不加前缀。
            card.blocks.push(Block::text(question));
        }
        if is_shot {
            if let Some(p) = &card.provenance.media_path {
                card.blocks.push(Block::text(format!("截图已存：{}", p)));
            }
        }
        if attach {
            if let Some(cur) = self.current() {
                card.links.push(Link {
                    to: cur.id.clone(),
                    rel: RelationKind::Extend,
                    why: Some(why.clone()),
                });
                // 挂了爹就不再是无处安放的待处理：进「整理中」。
                card.status = CardStatus::Organizing;
            }
        }

        self.cards.insert(0, card);
        self.selected = Some(0);
        self.persist_cards();
        self.capture_attach = true;
        self.capture_question_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.capture_why_state
            .update(cx, |state, cx| state.set_value("", window, cx));
        if let Some(id) = self.current().map(|c| c.id.clone()) {
            self.record_visit(id);
        }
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

    /// 确认出手：给当前卡建一条到 `to` 的边（对方自动获得回链，由 `inlinks_of` 派生）。
    fn connect_to(&mut self, to: NoteId, rel: RelationKind, window: &mut Window, cx: &mut App) {
        if let Some(cur) = self.current().cloned() {
            if cur.id != to {
                let mut card = cur;
                card.links.push(Link {
                    to: to.clone(),
                    rel,
                    why: Some("出手回链".into()),
                });
                card.updated = Utc::now();
                if let Some(idx) = self.cards.iter().position(|c| c.id == card.id) {
                    self.cards[idx] = card;
                }
                self.persist_cards();
            }
        }
        self.cancel_connect(window, cx);
    }

    /// （F4）登记册：聚合所有知识卡的标签 → 关键词稀疏索引（每词至多 REGISTRY_CAP 条）。
    fn registry_entries(&self) -> Vec<(String, Vec<NoteId>)> {
        let mut map: BTreeMap<String, Vec<NoteId>> = BTreeMap::new();
        for c in self.cards.iter().filter(|c| c.kind.is_stored()) {
            for t in &c.tags {
                map.entry(t.clone()).or_default().push(c.id.clone());
            }
        }
        map.into_iter()
            .map(|(k, mut v)| {
                v.dedup();
                v.truncate(REGISTRY_CAP);
                (k, v)
            })
            .collect()
    }

    /// （F5）进入重映视图：按天去重，必要时重算今日推送。
    fn open_feed(&mut self, window: &mut Window, cx: &mut App) {
        self.compute_feed(window, cx);
        self.view = ViewMode::Feed;
        self.notify_self(cx);
    }

    /// 重算今日推送（若今天还没算过）：写入 feed_state 并落盘。
    fn compute_feed(&mut self, _window: &mut Window, _cx: &mut App) {
        let today = today();
        if self.feed_state.last_date == today && !self.feed_state.shown.is_empty() {
            return;
        }
        let picks = self.pick_feed_cards();
        self.feed_state.last_date = today;
        self.feed_state.shown = picks;
        self.persist_feed();
    }

    /// 选卡算法：旧卡 / 未连接优先、惊喜优先于新旧、按日期种子稳定随机。
    fn pick_feed_cards(&self) -> Vec<NoteId> {
        let today = today();
        let pool: Vec<&Card> = self
            .cards
            .iter()
            .filter(|c| c.kind.is_stored() && !self.feed_state.shown.iter().any(|s| s == &c.id))
            .collect();
        if pool.is_empty() {
            return Vec::new();
        }
        let mut scored: Vec<(f64, &Card)> = pool
            .iter()
            .map(|c| {
                let link_count = c.links.len()
                    + self
                        .cards
                        .iter()
                        .filter(|o| o.id != c.id)
                        .map(|o| o.links.iter().filter(|l| l.to == c.id).count())
                        .sum::<usize>();
                let conn_score = 1.0 / (1.0 + link_count as f64); // 未连接优先
                let age_days = (Utc::now() - c.created).num_days().max(0) as f64;
                let age_score = (age_days / 30.0).min(5.0); // 旧卡优先，封顶
                let mut h: u64 = 0;
                for b in format!("{}{}", today, c.id).bytes() {
                    h = h.wrapping_mul(31).wrapping_add(b as u64);
                }
                let surprise = (h % 1000) as f64 / 1000.0; // 0..1 稳定随机
                let score = conn_score * 2.0 + age_score * 0.5 + surprise * 1.5;
                (score, *c)
            })
            .collect();
        scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        scored
            .iter()
            .take(FEED_COUNT)
            .map(|(_, c)| c.id.clone())
            .collect()
    }

    /// 卡片库落盘（单文件整体覆写）。失败静默——MVP 不阻断交互。
    fn persist_cards(&self) {
        let _ = save_cards(&self.cards_path, &self.cards);
    }

    /// feed 状态落盘。
    fn persist_feed(&self) {
        let _ = save_feed_state(&self.feed_state_path, &self.feed_state);
    }
}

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

/// 今天的日期串（%Y-%m-%d）。
fn today() -> String {
    Utc::now().format("%Y-%m-%d").to_string()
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
        // Esc 在根元素的 paint 阶段注册（on_key_down 内部转调 window.on_key_event，
        // 不能在 render 顶层直接调，否则 Prepaint 阶段触发 debug_assert_paint panic）。
        let esc_entity = state_entity.clone();
        // 纸卡拖拽的 move/up 挂在根元素：拖动中光标会离开卡面，事件必须全窗可达。
        let move_entity = state_entity.clone();
        let up_entity = state_entity.clone();
        v_flex()
            .relative()
            .size_full()
            .bg(desk_color(theme)) // 书桌：比界面卡深一档，衬出「卡上有卡」
            .text_color(theme.foreground)
            .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
                move_entity.update(cx, |s, cx| {
                    if s.drag_card_to(event.position) {
                        cx.notify();
                    }
                });
            })
            .on_mouse_up(MouseButton::Left, move |event: &MouseUpEvent, window, cx| {
                up_entity.update(cx, |s, cx| {
                    if s.end_card_drag(event.position, window) {
                        cx.notify();
                    }
                });
            })
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "Escape" {
                    esc_entity.update(cx, |state, cx| {
                        if state.writing {
                            state.exit_writing(true, window, cx);
                        } else if state.connect.is_some() {
                            state.cancel_connect(window, cx);
                        } else if state.capture.is_some() {
                            state.cancel_capture(window, cx);
                        }
                    });
                }
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .p(px(8.)) // 书桌留白：大卡不贴窗口边——露出桌沿+投影，整窗才读得出「一张大卡摆在桌上」
                    .child(
                        v_flex()
                            .size_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(theme.border)
                            .bg(theme.background) // 界面卡壳：一张卡的全幅展开态（卡头=标题栏/卡身/卡脚+工具栏）
                            .overflow_hidden()
                            .shadow_md()
                            // 卡头：品牌 + ID 面包屑 + 窗口控件（也是拖拽区）
                            .child(render_title_bar(&state, cx))
                            // 卡身：随视图模式切换（卡片 / 登记册 / 重映）
                            .child(match state.view {
                                ViewMode::Card => {
                                    render_full_card(&state, &state_entity, cx)
                                }
                                ViewMode::Registry => {
                                    render_registry(&state, &state_entity, cx)
                                }
                                ViewMode::Feed => render_feed(&state, &state_entity, cx),
                            })
                            // 卡脚：前后张导航 + 位置面包屑
                            .child(render_card_footer(&state, &state_entity, cx))
                            // 底部工具栏：登记册 / 重映 / 历史轨迹
                            .child(render_toolbar(&state, &state_entity, cx)),
                    ),
            )
            // 呼吸线吸入条：仅当用户就在应用里按热键时（阅读场景走独立悬浮卡）
            .when_some(state.capture.as_ref(), |this, draft| {
                this.when(draft.we_are_foreground, |this| {
                    this.child(render_capture_strip(draft, &state, &state_entity, cx))
                })
            })
            // 出手回链选择器：覆盖在当前卡之上
            .when(state.connect.is_some(), |this| {
                this.child(render_connect_picker(&state, &state_entity, cx))
            })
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
        let input = self.state.read(cx).capture_question_state.clone();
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
/// 一张卡都还没有时给空态提示（不摆货架）。
fn render_full_card(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    match state.current() {
        None => render_no_card(cx),
        Some(card) => {
            // 写作态：同一张卡变形成写作页（多行编辑器），不再渲染阅读态。
            if state.writing {
                if let Some(ta) = state.write_state.as_ref() {
                    return render_writing(
                        &card,
                        ta,
                        state.write_title_state.as_ref(),
                        state_entity,
                        cx,
                    );
                }
            }
            let card = card.clone();
            let inlinks = state.inlinks_of(&card);
            // 顺链摸瓜：点卡身的关系芯片 → 跳到目标卡（直链是链接强度序第一条）。
            let entity = state_entity.clone();
            let on_jump: OnJump = Rc::new(move |id: &NoteId, _, cx| {
                entity.update(cx, |state, cx| {
                    state.jump_to(id, cx);
                });
            });
            let theme = cx.theme();
            // 摆放偏移：拖到哪就停在哪（书桌上的纸卡，不钉死在居中位）。
            let (ox, oy) = state
                .card_offsets
                .get(&card.id.to_string())
                .copied()
                .unwrap_or((px(0.), px(0.)));
            // 拖拽：按下卡片即开始潜在拖拽（移动超阈值才生效，不干扰芯片点击）。
            let drag_entity = state_entity.clone();
            let drag_card_id = card.id.clone();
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
                                .min_h_full() // 撑满视口：卡片在书桌正中，而不是贴顶留一大片死空间
                                .flex()
                                .flex_col()
                                .items_center()
                                .px_6()
                                .py_6()
                                .child(
                                    // 纸卡本体：面积随内容自适应（宽高都不强撑），
                                    // 上限仍是行宽纪律 ≤700px。
                                    // my_auto = 垂直安全居中——卡片比视口矮时居中，
                                    // 比视口高时 margin 归零、从顶部完整可滚（不会被裁掉上半张）。
                                    v_flex()
                                        .max_w(px(READING_MEASURE))
                                        .my_auto()
                                        .gap(px(20.))
                                        .p(px(28.))
                                        .rounded(px(12.))
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.popover) // 纸卡：三表面里最亮的一层
                                        .shadow_md()
                                        .overflow_hidden() // 任何内容都不得画出纸卡圆角之外
                                        // 拖拽偏移用 relative 定位：不影响布局尺寸，
                                        // 也不会和居中的 auto margin 互相覆盖。
                                        .relative()
                                        .left(ox)
                                        .top(oy)
                                        .cursor(CursorStyle::OpenHand)
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            move |event: &MouseDownEvent, _, cx| {
                                                drag_entity.update(cx, |s, cx| {
                                                    s.begin_card_drag(
                                                        &drag_card_id,
                                                        event.position,
                                                    );
                                                    cx.notify();
                                                });
                                            },
                                        )
                                        // 解剖 8 标记全幅落位（类型/状态/ID/标题/正文/连接/回链/来源）
                                        .child(CardView::full(
                                            card.clone(),
                                            inlinks,
                                            Some(on_jump),
                                        ))
                                        // 「＋连接」：出手回链入口
                                        .child(render_connect_launch(state, state_entity, cx))
                                        // 待处理的念头：临时 / 整理中的卡，正文之后三问引导
                                        .when(
                                            matches!(
                                                card.status,
                                                CardStatus::Inbox | CardStatus::Organizing
                                            ),
                                            |this| {
                                                this.child(render_pending_callout(
                                                    &card, state, cx,
                                                ))
                                            },
                                        ),
                                ),
                        ),
                )
        }
    }
}

/// 写作页：当前卡的多行写作态。
/// 同一张卡从「阅读态」变形为「写作态」——界面连续统上的一次态变；
/// 行宽纪律 ≤700、衬线正文，编辑器填满、可滚；完成/取消回写或丢弃。
fn render_writing(
    card: &Card,
    ta: &gpui::Entity<TextareaState>,
    title_state: Option<&gpui::Entity<InputState>>,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let entity_done = state_entity.clone();
    let entity_cancel = state_entity.clone();
    let entity_status = state_entity.clone();
    let dot = match card.status {
        CardStatus::Inbox => theme.danger,
        CardStatus::Organizing => theme.warning,
        CardStatus::Linked => theme.info,
        CardStatus::Archived => theme.muted_foreground,
    };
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
                        .min_h_full() // 撑满视口，写作页垂直安全居中
                        .flex()
                        .flex_col()
                        .items_center()
                        .px_6()
                        .py_6()
                        .child(
                            v_flex()
                                .w_full()
                                .max_w(px(READING_MEASURE))
                                .my_auto()
                                .gap(px(12.))
                                // 锚定：你正在写哪张卡（状态点可点切状态 + 短 ID + 标题可写）
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("write-status")
                                                .size(px(7.))
                                                .rounded_full()
                                                .bg(dot)
                                                .cursor(CursorStyle::PointingHand)
                                                .on_click(move |_, _, cx| {
                                                    entity_status.update(cx, |s, cx| {
                                                        s.cycle_status(cx);
                                                    });
                                                }),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(short_id(&card.id)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .when_some(title_state, |this, ts| {
                                                    this.child(
                                                        Input::new(ts).id("write-title").w_full(),
                                                    )
                                                })
                                                .when(title_state.is_none(), |this| {
                                                    this.child(
                                                        div()
                                                            .font_family(READING_FONT)
                                                            .text_base()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .child(card.title.clone()),
                                                    )
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(card.status.label().to_string()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child("写作中"),
                                        ),
                                )
                                // 写作区：多行编辑器（Textarea），行宽纪律 + 衬线
                                .child(
                                    Textarea::new(ta)
                                        .w_full()
                                        .min_h(px(360.))
                                        .flex_1()
                                        .font_family(READING_FONT)
                                        .text_lg()
                                        .line_height(rems(1.75))
                                        .p(px(16.))
                                        .rounded(px(10.))
                                        .border_1()
                                        .border_color(theme.border)
                                        .bg(theme.popover),
                                )
                                // 出口：完成（回写落盘）/ 取消（丢弃）
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            Button::new("write-done")
                                                .primary()
                                                .flex_1()
                                                .icon(IconName::Check)
                                                .label("完成写作")
                                                .on_click(move |_, window, cx| {
                                                    entity_done.update(cx, |s, cx| {
                                                        s.exit_writing(true, window, cx);
                                                        cx.notify();
                                                    });
                                                }),
                                        )
                                        .child(
                                            Button::new("write-cancel")
                                                .ghost()
                                                .flex_1()
                                                .label("取消")
                                                .on_click(move |_, window, cx| {
                                                    entity_cancel.update(cx, |s, cx| {
                                                        s.exit_writing(false, window, cx);
                                                        cx.notify();
                                                    });
                                                }),
                                        ),
                                ),
                        ),
                ),
        )
}

/// 「＋连接」入口：点在卡身底部，打开出手回链选择器。
fn render_connect_launch(
    _state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    _cx: &App,
) -> Div {
    let entity = state_entity.clone();
    h_flex()
        .justify_center()
        .pt_4()
        .child(
            Button::new("launch-connect")
                .ghost()
                .icon(IconName::Link2)
                .label("＋连接（出手回链）")
                .on_click(move |_, _, cx| {
                    entity.update(cx, |state, cx| state.open_connect(cx));
                }),
        )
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

/// 呼吸线吸入条：⌥⇧C / ⌥⇧X 捕到内容后，窗口中央浮现一张小纸条——
/// 顶部呼吸线（按 breath 相位脉动）+ 刊头（呼吸点）/ 引文预览 / 出处行 / 我的问题 / 两个出口。
fn render_capture_strip(
    draft: &CaptureDraft,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    div()
        .absolute()
        .size_full()
        .bg(gpui::black().opacity(0.35)) // 桌面压暗，突出纸条
        .flex()
        .items_center()
        .justify_center()
        .child(capture_card_content(draft, state, state_entity, cx, false))
}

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
    let entity_save_close = state_entity.clone();
    let entity_target_attach = state_entity.clone();
    let entity_target_new = state_entity.clone();
    let entity_cancel = state_entity.clone();
    // 落卡仪式：挂靠必须有「为什么」，否则主按钮禁用（裸链在创建时就被拦住）。
    let why_now = state.capture_why_state.read(cx).value().to_string();
    let has_host = state.current().is_some();
    let attach = state.capture_attach && has_host;
    let can_save = !attach || !why_now.trim().is_empty();
    let main_label = match state.current() {
        Some(c) => format!("挂到 {}", short_id(&c.id)),
        None => "落卡".to_string(),
    };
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

    // 落点选择（仪式第一问：这是谁的孩子？）——挂靠选中时描边转朱砂。
    let target_row = h_flex()
        .gap_2()
        .when(has_host, |this| {
            this.child(
                div()
                    .id("capture-target-attach")
                    .px_2()
                    .py(px(3.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if attach { ink } else { theme.border })
                    .text_xs()
                    .text_color(if attach { ink } else { theme.muted_foreground })
                    .cursor(CursorStyle::PointingHand)
                    .child("挂到这张卡")
                    .on_click(move |_, _, cx| {
                        entity_target_attach.update(cx, |s, cx| {
                            s.capture_attach = true;
                            cx.notify();
                        });
                    }),
            )
        })
        .child(
            div()
                .id("capture-target-new")
                .px_2()
                .py(px(3.))
                .rounded(px(4.))
                .border_1()
                .border_color(if attach { theme.border } else { ink })
                .text_xs()
                .text_color(if attach { theme.muted_foreground } else { ink })
                .cursor(CursorStyle::PointingHand)
                .child("另起一张")
                .on_click(move |_, _, cx| {
                    entity_target_new.update(cx, |s, cx| {
                        s.capture_attach = false;
                        cx.notify();
                    });
                }),
        );

    // 出口按钮（恒定在底部，不被引文挤出——修「没有保存按钮」）。
    let footer = v_flex()
        .gap_2()
        .child(target_row)
        .child(
            Button::new("capture-save")
                .primary()
                .w_full()
                .icon(IconName::Check)
                .label(if attach { main_label } else { "另起一张".to_string() })
                .disabled(!can_save)
                .on_click(move |_, window, cx| {
                    entity_save.update(cx, |s, cx| {
                        let attach = s.capture_attach && s.current().is_some();
                        s.confirm_capture(Some(attach), window, cx);
                        // 裸链被拦时卡片还在（capture 未清），窗口不能关。
                        if s.capture.is_none() {
                            s.strip_window = None;
                        }
                        cx.notify();
                    });
                    if floating && entity_save_close.read(cx).capture.is_none() {
                        window.remove_window();
                    }
                }),
        )
        .when(attach && why_now.trim().is_empty(), |this| {
            this.child(
                div()
                    .text_xs()
                    .text_color(ink)
                    .child("先说一句为什么挂到它——裸链不落卡"),
            )
        });

    // 卡头：状态点 + ID 面包屑（与 CardView::full 同一语言）+ 取消。
    // 这是「一张正在生成的卡」，头是卡头，不是窗口刊头——把非卡元素收编回卡片。
    let header = h_flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .size(px(7.))
                .rounded_full()
                .bg(theme.danger), // 新捕 = Inbox（朱砂），与 CardView 状态点一致
        )
        .child(
            div()
                .font_family(MONO_FONT)
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("新的菩提 · #temp"),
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
                        s.strip_window = None;
                        cx.notify();
                    });
                    if floating {
                        window.remove_window();
                    }
                }),
        );

    // 引文预览（朱砂引线）；限定高度，确保按钮恒定可见。
    let quote_block = div().when(draft.got_text, |this| {
        this.child(
            div()
                .border_l_2()
                .border_color(ink)
                .pl_3()
                .font_family(READING_FONT)
                .text_base()
                .line_height(rems(1.6))
                .max_h(px(96.))
                .overflow_y_scrollbar()
                .child(draft.quote.clone()),
        )
    }).when(!draft.got_text && draft.media_dib.is_some(), |this| {
        this.child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("截图已捕获——将落盘为来源卡（OCR 文本待接入）"),
        )
    }).when(!draft.got_text && draft.media_dib.is_none(), |this| {
        this.child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child("没捕到新文字——先在源界面选中文字，再按 ⌥⇧C"),
        )
    });

    // 出处行（#8）：等宽。App · 窗口标题 · 时间（自动带，不可改）
    let provenance = div()
        .font_family(MONO_FONT)
        .text_xs()
        .text_color(theme.muted_foreground)
        .min_w_0() // 与卡内其它行一致：长标题在卡内收成省略号，不溢出
        .truncate()
        .child(format!("出处 · {}", provenance_parts.join(" · ")));

    // 自己的话：zettelkasten 笔记主输入
    let note_input = Input::new(&state.capture_question_state)
        .id("capture-question")
        .w_full();

    // 卡身：纸卡外壳——与 CardView::full 同一套圆角/描边/底色/投影。
    // 浮在选区旁 = 一张正在生成的卡，不是独立窗口面板（收编非卡元素）。
    let card = v_flex()
        .rounded(px(12.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .overflow_hidden()
        .child(header.p(px(14.)))
        .child(div().h(px(1.)).bg(theme.border.opacity(0.5)))
        .child(
            v_flex()
                .gap(px(14.))
                .p(px(14.))
                .child(quote_block)
                .child(provenance)
                .child(note_input)
                // 仪式第二问：挂靠时必填「为什么」——连接语义在诞生瞬间写死，不留到以后补。
                .when(attach, |this| {
                    this.child(Input::new(&state.capture_why_state).id("capture-why").w_full())
                }),
        )
        .child(footer.p(px(14.)));

    if floating {
        // 浮在选区旁：透明窗口 + 略透纸卡（保留「偏虚」的轻盈感）+ 柔影抬起。
        div()
            .size_full()
            .p(px(2.))
            .child(card.bg(theme.background.opacity(0.97)).shadow_md())
    } else {
        // 主窗口 overlay：纸卡压暗衬托。
        card
            .w_full()
            .max_w(px(560.))
            .mx_6()
            .shadow_md()
    }
}

/// （F4）整理台：一张 Structure 卡全幅展开成整理界面（连续统 L5）。
/// 卡网格（迷你卡点击跳卡）+ 关键词索引——它本身即界面，不是侧栏/面板。
fn render_registry(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let entries = state.registry_entries();
    let entity = state_entity.clone();
    // 搜索：命中的卡（空查询 = 全部）。计数跟着过滤结果走。
    let shown = state.filtered_cards(cx);
    let querying = !state.registry_query(cx).is_empty();
    let shown_count = shown.len();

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
                        .max_w(px(960.))
                        .gap(px(16.))
                        // 整理台：一张 Structure 卡全幅展开成整理界面（连续统 L5）。
                        // 它本身即界面，不是侧栏/面板；网格是这张卡「身体」的整理态呈现。
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    Icon::new(IconName::Layers)
                                        .size_5()
                                        .text_color(theme.foreground),
                                )
                                .child(
                                    div()
                                        .font_family(READING_FONT)
                                        .text_2xl()
                                        .font_weight(FontWeight::BOLD)
                                        .child("整理台"),
                                )
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("DESK"),
                                )
                                .child(div().flex_1())
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(if querying {
                                            format!("命中 {} / {}", shown_count, state.cards.len())
                                        } else {
                                            format!("{} 张", state.cards.len())
                                        }),
                                ),
                        )
                        // 搜索框：标题 / 正文 / 出处实时过滤（电脑原生的索引，不必靠编号）。
                        .child(Input::new(&state.registry_query_state).id("registry-query").w_full())
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("点任意卡跳过去 · 沿 strand 顺链摸瓜 · 拖出书桌即独立成卡"),
                        )
                        // 空态：真的没卡，或搜了但没命中。
                        .when(state.cards.is_empty(), |this| {
                            this.child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("还没有卡片——点「新卡」写一张，或去别处选中文字按 ⌥⇧C。"),
                            )
                        })
                        .when(!state.cards.is_empty() && shown_count == 0, |this| {
                            this.child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("没有命中的卡片——换个词试试。"),
                            )
                        })
                        .when(shown_count > 0, |this| {
                            this.child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_3()
                                    .children(shown.iter().map(|card| {
                                        let cid = card.id.clone();
                                        let cid_label = short_id(&cid);
                                        let jump = entity.clone();
                                        let dot = match card.status {
                                            CardStatus::Inbox => theme.danger,
                                            CardStatus::Organizing => theme.warning,
                                            CardStatus::Linked => theme.info,
                                            CardStatus::Archived => theme.muted_foreground,
                                        };
                                        v_flex()
                                            .id(format!("desk-card-{}", cid_label))
                                            .w(px(220.))
                                            .h(px(140.))
                                            .gap(px(6.))
                                            .p(px(12.))
                                            .rounded(px(10.))
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(theme.popover) // 迷你卡也是纸：与全幅纸卡同色
                                            .cursor(CursorStyle::PointingHand)
                                            .hover(|this| {
                                                this.border_color(theme.link)
                                            })
                                            .on_click(move |_, _, cx| {
                                                jump.update(cx, |state, cx| {
                                                    state.jump_to(&cid, cx);
                                                });
                                            })
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        div().size(px(7.)).rounded_full().bg(dot),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(MONO_FONT)
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .child(cid_label),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .font_family(READING_FONT)
                                                    .text_base()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .line_clamp(2)
                                                    .child(card.title.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .line_clamp(3)
                                                    .child(card_snippet(card)),
                                            )
                                    }))
                            )
                        })
                        // 关键词索引：沿用登记册的稀疏索引（每词至多挂几条卡号）。
                        .when(!entries.is_empty(), |this| {
                            this.child(
                                v_flex()
                                    .gap(px(4.))
                                    .pt(px(8.))
                                    .child(
                                        div()
                                            .font_family(MONO_FONT)
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("索引 · INDEX"),
                                    )
                                    .children(entries.into_iter().map(|(term, ids)| {
                                        let term_entity = entity.clone();
                                        v_flex()
                                            .gap_1()
                                            .py_2()
                                            .border_t_1()
                                            .border_color(theme.border)
                                            .child(
                                                div()
                                                    .font_family(MONO_FONT)
                                                    .text_sm()
                                                    .text_color(theme.foreground)
                                                    .child(format!(
                                                        "{}  ·  {} 条",
                                                        term,
                                                        ids.len()
                                                    )),
                                            )
                                            .child(
                                                h_flex()
                                                    .flex_wrap()
                                                    .gap_1()
                                                    .children(ids.into_iter().enumerate().map(
                                                        move |(i, id)| {
                                                            let cid = id.clone();
                                                            let jump = term_entity.clone();
                                                            div()
                                                                .id(format!(
                                                                    "reg-chip-{}-{}",
                                                                    i,
                                                                    short_id(&cid)
                                                                ))
                                                                .px_2()
                                                                .py(px(3.))
                                                                .rounded(px(4.))
                                                                .border_1()
                                                                .border_color(theme.border)
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .cursor(CursorStyle::PointingHand)
                                                                .hover(|this| {
                                                                    this.border_color(theme.link)
                                                                        .text_color(theme.link)
                                                                })
                                                                .child(short_id(&cid))
                                                                .on_click(move |_, _, cx| {
                                                                    jump.update(cx, |state, cx| {
                                                                        state.jump_to(&cid, cx);
                                                                    });
                                                                })
                                                        },
                                                    )),
                                            )
                                    })),
                            )
                        }),
                    ),
                ),
        )
}

/// （F5）重映视图：今日随机重现的旧卡 / 未出手卡。
fn render_feed(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let shown = state.feed_state.shown.clone();
    let entity = state_entity.clone();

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
                                .gap(px(16.))
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            Icon::new(IconName::Sparkles)
                                                .size_5()
                                                .text_color(cinnabar(theme)),
                                        )
                                        .child(
                                            div()
                                                .font_family(READING_FONT)
                                                .text_2xl()
                                                .font_weight(FontWeight::BOLD)
                                                .child("今日重映"),
                                        )
                                        .child(
                                            div()
                                                .font_family(MONO_FONT)
                                                .text_xs()
                                                .text_color(theme.muted_foreground)
                                                .child(state.feed_state.last_date.clone()),
                                        ),
                                )
                                .when(shown.is_empty(), |this| {
                                    this.child(
                                        div()
                                            .text_sm()
                                            .text_color(theme.muted_foreground)
                                            .child("今日暂无旧卡可重映（库里还没有可回访的卡）。"),
                                    )
                                })
                                .children(shown.into_iter().filter_map(|id| {
                                    let card = state.cards.iter().find(|c| c.id == id)?;
                                    let card = card.clone();
                                    let open_entity = entity.clone();
                                    let link_entity = entity.clone();
                                    let cid = card.id.clone();
                                    Some(
                                        v_flex()
                                            .gap_2()
                                            .p_4()
                                            .rounded(px(6.))
                                            .border_1()
                                            .border_color(theme.border)
                                            .bg(theme.muted)
                                            .child(
                                                h_flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .font_family(READING_FONT)
                                                            .text_base()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .child(card.title.clone()),
                                                    )
                                                    .child(
                                                        div()
                                                            .font_family(MONO_FONT)
                                                            .text_xs()
                                                            .text_color(theme.muted_foreground)
                                                            .child(short_id(&card.id)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.muted_foreground)
                                                    .child(card.status.label().to_string()),
                                            )
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .child(
                                                        Button::new(format!("feed-open-{}", short_id(&cid)))
                                                            .ghost()
                                                            .label("打开")
                                                            .on_click({
                                                                let cid = cid.clone();
                                                                move |_, _, cx| {
                                                                    open_entity.update(cx, |state, cx| {
                                                                        state.jump_to(&cid, cx);
                                                                    });
                                                                }
                                                            }),
                                                    )
                                                    .child(
                                                        Button::new(format!("feed-link-{}", short_id(&cid)))
                                                            .ghost()
                                                            .icon(IconName::Link2)
                                                            .label("去连接")
                                                            .on_click({
                                                                let cid = cid.clone();
                                                                move |_, _, cx| {
                                                                    link_entity.update(cx, |state, cx| {
                                                                        state.jump_to(&cid, cx);
                                                                        state.open_connect(cx);
                                                                    });
                                                                }
                                                            }),
                                                    ),
                                            ),
                                    )
                                })),
                        ),
                ),
        )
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
                state.connect_to(to.clone(), rel, window, cx);
                cx.notify();
            });
        })
}

/// 卡头（自定义标题栏，替代被 `appears_transparent` 隐藏的系统标题栏）：
/// - 左侧品牌区可拖拽移动窗口（Win32 `WM_NCLBUTTONDOWN + HTCAPTION`）；
/// - 品牌之后是 ID 面包屑：你在哪张卡 / 哪个视图（防迷路）；
/// - 右侧手绘最小化 / 最大化 / 关闭按钮。
fn render_title_bar(state: &AppState, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let crumb = match state.view {
        ViewMode::Card => state
            .current()
            .map(|c| format!("{} · {}", short_id(&c.id), c.title.clone())),
        ViewMode::Registry => Some("整理台 · DESK".to_string()),
        ViewMode::Feed => Some("今日重映 · TODAY".to_string()),
    }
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
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child("无相笔记"),
                )
                .child(
                    div()
                        .font_family(MONO_FONT)
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .when(state.view == ViewMode::Card, |this| {
                            this.child(short_id(
                                &state.current().map(|c| c.id.clone()).unwrap_or_else(|| NoteId::Timestamp("".into())),
                            ))
                        })
                        .when(state.view != ViewMode::Card, |this| {
                            this.child(match state.view {
                                ViewMode::Registry => "整理台".to_string(),
                                ViewMode::Feed => "重映".to_string(),
                                ViewMode::Card => "".to_string(),
                            })
                        }),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .truncate()
                        .child(crumb),
                ),
        )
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

/// 底部工具栏：登记册 / 重映 / 历史轨迹（上一步·下一步）。
fn render_toolbar(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let entity_reg = state_entity.clone();
    let entity_feed = state_entity.clone();
    let entity_write = state_entity.clone();
    let entity_back = state_entity.clone();
    let entity_fwd = state_entity.clone();
    let reg_label = if matches!(state.view, ViewMode::Registry) {
        "退出整理台"
    } else {
        "整理台"
    };
    let entity_new = state_entity.clone();
    let can_back = state.history_cursor > 0;
    let can_fwd = state.history_cursor + 1 < state.history.len();
    h_flex()
        .h(px(34.))
        .flex_shrink_0()
        .items_center()
        .gap_1()
        .px_3()
        .bg(theme.background)
        .border_t_1()
        .border_color(theme.border)
        .child(
            Button::new("tool-registry")
                .ghost()
                .icon(IconName::LayoutGrid)
                .label(reg_label)
                .on_click(move |_, _, cx| {
                    entity_reg.update(cx, |state, cx| {
                        state.view = if matches!(state.view, ViewMode::Registry) {
                            ViewMode::Card
                        } else {
                            ViewMode::Registry
                        };
                        cx.notify();
                    });
                }),
        )
        .child(
            Button::new("tool-feed")
                .ghost()
                .icon(IconName::Sparkles)
                .label("重映")
                .on_click(move |_, window, cx| {
                    entity_feed.update(cx, |state, cx| state.open_feed(window, cx));
                }),
        )
        // 写作态开关：当前卡在阅读态 ↔ 写作页之间变形（仅当确实有一张卡时）。
        .child(
            Button::new("tool-write")
                .ghost()
                .icon(if state.writing {
                    IconName::Check
                } else {
                    IconName::PenLine
                })
                .label(if state.writing {
                    "完成写作"
                } else {
                    "写作"
                })
                .disabled(state.current().is_none())
                .on_click(move |_, window, cx| {
                    entity_write.update(cx, |state, cx| state.toggle_writing(window, cx));
                }),
        )
        .child(div().flex_1())
        // 手动建卡：不靠热键也能开一张新纸（进写作态）。
        .child(
            Button::new("tool-new")
                .ghost()
                .icon(IconName::Plus)
                .label("新卡")
                .on_click(move |_, window, cx| {
                    entity_new.update(cx, |state, cx| state.new_card(window, cx));
                }),
        )
        .child(
            Button::new("tool-back")
                .ghost()
                .icon(IconName::ArrowLeft)
                .label("历史←")
                .disabled(!can_back)
                .on_click(move |_, _, cx| {
                    entity_back.update(cx, |state, cx| {
                        state.go_back();
                        cx.notify();
                    });
                }),
        )
        .child(
            Button::new("tool-forward")
                .ghost()
                .icon(IconName::ArrowRight)
                .label("历史→")
                .disabled(!can_fwd)
                .on_click(move |_, _, cx| {
                    entity_fwd.update(cx, |state, cx| {
                        state.go_forward();
                        cx.notify();
                    });
                }),
        )
}

/// 「待处理」提示条：临时 / 整理中的卡片，正文之后显示。
///
/// 游戏加载提示式——单行小字轮播三问（约 2.4s 一换，见轮询任务的
/// `tip_index` 推进），呼吸点轻脉动，纸片质感但轻到几乎不占注意力。
/// 旧版的大红框三问面板太抢戏，已废。
fn render_pending_callout(
    card: &Card,
    state: &AppState,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let ink = cinnabar(theme);
    const QUESTIONS: [&str; 3] = [
        "① 它在说什么？",
        "② 这对我意味着什么？",
        "③ 它与什么有关？",
    ];
    let tip = QUESTIONS[state.tip_index % QUESTIONS.len()];
    let status_label = if card.status == CardStatus::Inbox {
        "未编号"
    } else {
        "整理中"
    };

    h_flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        // 呼吸点：轻脉动（0.35↔0.6），比捕捉条的弱一档
        .child(
            div()
                .size(px(5.))
                .rounded_full()
                .bg(ink)
                .opacity(if state.breath { 0.6 } else { 0.35 }),
        )
        .child(
            div()
                .text_xs()
                .text_color(ink)
                .child("待处理"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(tip),
        )
        .child(div().flex_1())
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(status_label),
        )
        .child(
            Button::new("start-organizing")
                .ghost()
                .label("开始整理 →")
                .on_click(|_, _, _| {}),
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

            // 屏幕边缘呼吸线：阅读场景下的唯一反馈通道（独立线程，永不抢焦点）。
            platform::spawn_edge_breath();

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

            gpui_kit::open_window(
                WindowOptions {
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
                    let weak = state.downgrade();
                    state.update(cx, |s, _| s.bind(weak));
                    cx.new(|cx| RootView::new(state.clone(), cx))
                },
            )
            .expect("failed to open EmptyNotes window");
        });
}
