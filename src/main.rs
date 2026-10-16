//! 无相笔记 (EmptyNotes) — 主界面入口：三栏「文献工作台」。
//!
//! 设计系统（依据 docs/prd.md §5.0 与桌面《UI 设计方案》）：
//! - 主题 `themes/emptynotes.json`：纸白 `#FAF9F6` / 墨 `#1C1B1A` /
//!   朱砂 `#B5443A` / 暖灰白 `#E8E4DC`；深色为深墨 `#16161A` + 米白。
//!   朱砂是稀缺的注意力资源——只用于待处理提醒、引线与链接，不做装饰。
//! - 排版：界面文字用系统无衬线；阅读区用衬线（Noto Serif SC，思源宋体同源），
//!   18px / 行高 1.75 / 行宽 ≤ 700px（约 38 个汉字）。
//! - 左栏 = 处理流水线（WORKFLOW 状态筛选 + MATERIALS 素材序列），不是文件导航；
//! - 中栏 = 思考区：阅读 + 原子化四步（切分/标注/编号/关联）+ 三问引导框；
//! - 右栏 = 出处与关联：来源、选中摘录、标签、相关卡片（理由 + 强度）。
//!
//! 组件全部来自 gpui-kit 0.7.3（Sidebar / Toolbar / StatusBar / h_resizable /
//! Badge / Tag）；素材列表为实现 `SidebarItem` 的自定义双行项。
//!
//! 方法论（zettelkasten.de）：状态流水线而非文件夹（反对预分类）、工具栏四步
//! 对应原子化、右栏出处面板对抗收藏者谬误。

use std::borrow::Cow;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::*;
use gpui_kit::component::Collapsible;
use gpui_kit::component::badge::Badge;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::resizable::{h_resizable, resizable_panel};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarFooter, SidebarGroup, SidebarItem,
};
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::tag::{Tag, TagVariant};
use gpui_kit::component::toolbar::{Toolbar, ToolbarGroup};
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::component::{ActiveTheme, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::assets::{AllAssets, IconName};
use gpui::{FontWeight, Hsla};

use emptynotes::models::material::{MaterialState, SourceKind};
use emptynotes::models::zettel::Zettel;

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;

/// 相关卡片：标题 + 关联理由 + 关系强度（0–100）。
/// 「为什么有关」比「有关」重要——连接必须有语义，而不是裸链接。
#[derive(Clone)]
struct RelatedNote {
    title: String,
    reason: String,
    strength: u8,
}

/// 面向 UI 的「素材」视图模型：一条被捕获、待处理或已连接的资料。
#[derive(Clone)]
struct Material {
    /// 稳定标识（切分 / 关联 / 编号等 workflow 操作的锚点；当前仅预留）。
    #[allow(dead_code)]
    id: String,
    title: String,
    /// 一行摘要（来自正文首行）：预留给搜索结果 / 每日重映等场景，
    /// 当前三栏界面按设计稿不展示（列表密度优先）。
    #[allow(dead_code)]
    summary: String,
    content: String,
    source_kind: SourceKind,
    source_title: Option<String>,
    source_url: Option<String>,
    excerpt: Option<String>,
    tags: Vec<String>,
    state: MaterialState,
    created_at: String,
    related: Vec<RelatedNote>,
}

impl Material {
    fn from_zettel(z: &Zettel) -> Self {
        // 摘要只取首行非空内容，并截断——列表里永远不允许出现多行正文。
        let summary = z
            .content
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim();
        let summary = if summary.chars().count() > 60 {
            format!("{}…", summary.chars().take(60).collect::<String>())
        } else {
            summary.to_string()
        };
        Material {
            id: format!("{}", z.id),
            title: z.title.clone(),
            summary,
            content: z.content.clone(),
            source_kind: z.source_kind,
            source_title: z.source_title.clone(),
            source_url: z.source_url.clone(),
            excerpt: z.excerpt.clone(),
            tags: z.tags.clone(),
            state: z.state,
            created_at: z.created_at.format("%Y-%m-%d %H:%M").to_string(),
            related: Vec::new(),
        }
    }

    fn source_icon(&self) -> IconName {
        match self.source_kind {
            SourceKind::Manual => IconName::FilePen,
            SourceKind::WebClip => IconName::Globe,
            SourceKind::VoiceTranscript => IconName::Mic,
            SourceKind::ImageOcr => IconName::Scan,
            SourceKind::PdfAnnotation => IconName::BookOpen,
        }
    }

    /// 来源显示名：优先原标题，否则退回来源类型。
    fn source_display(&self) -> String {
        self.source_title
            .clone()
            .unwrap_or_else(|| self.source_kind.label().to_string())
    }

    /// 是否仍待处理（临时 / 整理中）——决定阅读区是否显示三问引导框。
    fn needs_processing(&self) -> bool {
        matches!(self.state, MaterialState::Inbox | MaterialState::Organizing)
    }
}

/// 工作区状态：被渲染、被交互的单一数据源。
struct AppState {
    materials: Vec<Material>,
    /// 选中的素材在 `materials` 中的下标。
    selected: Option<usize>,
    /// 当前状态过滤；`None` 表示「全部」。
    filter: Option<MaterialState>,
}

impl AppState {
    fn new(inbox_dir: &Path) -> Self {
        let mut materials = load_zettels(inbox_dir);
        materials.extend(seed_materials());
        // 新收集的排在前，符合「临时队列」直觉。
        materials.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Self {
            materials,
            selected: None,
            filter: None,
        }
    }

    /// 当前过滤下可见素材的下标。
    fn visible(&self) -> Vec<usize> {
        self.materials
            .iter()
            .enumerate()
            .filter(|(_, m)| self.filter.map_or(true, |f| m.state == f))
            .map(|(i, _)| i)
            .collect()
    }

    fn count_for(&self, state: Option<MaterialState>) -> usize {
        match state {
            None => self.materials.len(),
            Some(s) => self.materials.iter().filter(|m| m.state == s).count(),
        }
    }
}

/// 从磁盘加载某个目录下的所有 zettel JSON（inbox / archive 等）。
fn load_zettels(dir: &Path) -> Vec<Material> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(data) = fs::read_to_string(&path) {
                    if let Ok(z) = serde_json::from_str::<Zettel>(&data) {
                        out.push(Material::from_zettel(&z));
                    }
                }
            }
        }
    }
    out
}

/// 一批精心构造的演示素材，用于展示出处 / 标签 / 关联等文献管理特性。
/// 标题保持简短——侧栏列表是单行主标题，长标题会被裁掉。
fn seed_materials() -> Vec<Material> {
    vec![
        Material {
            id: "seed-reading".into(),
            title: "把阅读变成思考".into(),
            summary: "阅读是输入，写作是输出；卡片盒让两者在同一条链路上发生。".into(),
            content: "阅读是输入，写作是输出；卡片盒让两者在同一条链路上发生。\n\n与其在书页边角写批注，不如把每一处有共鸣的句子拆成一张原子卡片，再为它写一句自己的话。当卡片足够多，连接自然涌现——这才是「理解」的可观测形态。\n\n方法上：先捕获（capture），再整理（organize），后连接（link），最后归档（archive）。".into(),
            source_kind: SourceKind::WebClip,
            source_title: Some("zettelkasten.de · Overview".into()),
            source_url: Some("https://zettelkasten.de/overview/".into()),
            excerpt: Some("The Zettelkasten Method is a system for note-taking and knowledge management. It is not about collecting notes, but about developing ideas.".into()),
            tags: vec!["阅读方法".into(), "Zettelkasten".into()],
            state: MaterialState::Organizing,
            created_at: "2026-10-14 09:12".into(),
            related: vec![
                RelatedNote { title: "原子化笔记".into(), reason: "共同讨论「理解如何发生」".into(), strength: 92 },
                RelatedNote { title: "卡片写法".into(), reason: "同属阅读方法链条".into(), strength: 64 },
            ],
        },
        Material {
            id: "seed-deepwork".into(),
            title: "《深度工作》批注".into(),
            summary: "注意力是稀缺资源，需要被当作资产来配置，而非被默认消耗。".into(),
            content: "注意力是稀缺资源，需要被当作资产来配置，而非被默认消耗。\n\n作者提出：高质量产出 = 时间 × 专注强度。把「是否进入深度状态」当作每日第一决策，比「做了多少事」更接近真实产出。".into(),
            source_kind: SourceKind::PdfAnnotation,
            source_title: Some("Deep Work (PDF)".into()),
            source_url: None,
            excerpt: Some("The key is to transform your mind to support the pursuit of regularly distributed concentration.".into()),
            tags: vec!["专注".into(), "效率".into()],
            state: MaterialState::Linked,
            created_at: "2026-10-13 21:40".into(),
            related: vec![
                RelatedNote { title: "注意力管理".into(), reason: "注意力是深度工作的前置条件".into(), strength: 78 },
            ],
        },
        Material {
            id: "seed-voice".into(),
            title: "周三散步的口述".into(),
            summary: "工具的克制，来自对「想做什么」的清醒。".into(),
            content: "周三散步时想到：工具的克制，来自对「想做什么」的清醒。少一个按钮，多一分留白。\n\n无相笔记的核心诉求，是想收纳一切 raw 的收集——手写的、拍下来的、说出来的，先收进来，再慢慢长成网络。".into(),
            source_kind: SourceKind::VoiceTranscript,
            source_title: None,
            source_url: None,
            excerpt: None,
            tags: vec!["灵感".into()],
            state: MaterialState::Inbox,
            created_at: "2026-10-14 07:05".into(),
            related: vec![],
        },
        Material {
            id: "seed-essay".into(),
            title: "少即是多的随笔".into(),
            summary: "产品的品味，藏在它「拒绝做什么」里。".into(),
            content: "产品的品味，藏在它「拒绝做什么」里。无相笔记选择不成为又一个富文本编辑器，也不成为心理诊所——它只帮你把世界收集进来，再慢慢长成自己的网络。".into(),
            source_kind: SourceKind::Manual,
            source_title: None,
            source_url: None,
            excerpt: None,
            tags: vec!["产品哲学".into()],
            state: MaterialState::Archived,
            created_at: "2026-10-10 18:22".into(),
            related: vec![
                RelatedNote { title: "无相笔记定位".into(), reason: "同一产品哲学的不同表述".into(), strength: 55 },
            ],
        },
        Material {
            id: "seed-ocr".into(),
            title: "白板上的知识网络".into(),
            summary: "OCR 识别出的随手草图，待整理成节点与连线。".into(),
            content: "白板上画了一张以「我」为中心的星型网络：阅读 → 卡片 → 连接 → 结构笔记。OCR 文本略杂乱，需在整理中阶段重排。".into(),
            source_kind: SourceKind::ImageOcr,
            source_title: None,
            source_url: None,
            excerpt: None,
            tags: vec!["架构".into()],
            state: MaterialState::Inbox,
            created_at: "2026-10-14 10:31".into(),
            related: vec![],
        },
    ]
}

/// 左栏行：过滤器与素材列表共用的一种行形态。
///
/// 实现 `SidebarItem` 后可直接作为 `SidebarGroup` 的子项——保留侧栏的分组
/// 标签、折叠语义与主题联动，同时获得双行素材项（标题 + 来源·时间）的密度。
#[derive(Clone)]
struct RailItem {
    icon: Option<IconName>,
    /// 主行文字。
    title: String,
    /// 副行文字（素材行：来源 · 时间）；`None` 表示单行（过滤器）。
    meta: Option<String>,
    /// 计数徽章（过滤器行）。
    badge: Option<usize>,
    /// 状态点颜色（素材行）。
    dot: Option<Hsla>,
    active: bool,
    disabled: bool,
    on_click: Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>,
    collapsed: bool,
}

impl RailItem {
    /// 状态流水线中的一行过滤器（图标 + 名称 + 计数徽章）。
    fn filter(
        icon: IconName,
        label: &'static str,
        count: usize,
        active: bool,
        state_entity: &Entity<AppState>,
        target: Option<MaterialState>,
    ) -> Self {
        let entity = state_entity.clone();
        RailItem {
            icon: Some(icon),
            title: label.to_string(),
            meta: None,
            badge: Some(count),
            dot: None,
            active,
            disabled: false,
            on_click: Rc::new(move |_, _, app| {
                app.update_entity(&entity, |s, cx| {
                    // 再点一次同一个状态则取消过滤（回到「全部」）。
                    s.filter = if s.filter == target { None } else { target };
                    s.selected = None;
                    cx.notify();
                });
            }),
            collapsed: false,
        }
    }

    /// 素材序列中的一行（来源图标 + 标题 + 来源·时间 + 状态点）。
    fn material(
        m: &Material,
        idx: usize,
        selected: bool,
        state_entity: &Entity<AppState>,
        cx: &App,
    ) -> Self {
        let entity = state_entity.clone();
        let theme = cx.theme();
        RailItem {
            icon: Some(m.source_icon()),
            title: m.title.clone(),
            meta: Some(format!("{} · {}", m.source_kind.label(), short_time(&m.created_at))),
            badge: None,
            dot: Some(state_color(m.state, theme)),
            active: selected,
            disabled: false,
            on_click: Rc::new(move |_, _, app| {
                app.update_entity(&entity, |s, cx| {
                    s.selected = Some(idx);
                    cx.notify();
                });
            }),
            collapsed: false,
        }
    }

    /// 空状态提示行（不可点击）。
    fn hint(text: &str) -> Self {
        RailItem {
            icon: None,
            title: text.to_string(),
            meta: None,
            badge: None,
            dot: None,
            active: false,
            disabled: true,
            on_click: Rc::new(|_, _, _| {}),
            collapsed: false,
        }
    }
}

impl SidebarItem for RailItem {
    fn render(self, id: impl Into<ElementId>, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let RailItem {
            icon,
            title,
            meta,
            badge,
            dot,
            active,
            disabled,
            on_click,
            collapsed: _,
        } = self;

        div()
            .id(id)
            .w_full()
            .px_2()
            .py(px(5.))
            .rounded(px(4.))
            .when(active, |this| this.bg(theme.sidebar_accent))
            .when(!active && !disabled, |this| {
                this.hover(|this| this.bg(theme.sidebar_accent.opacity(0.45)))
            })
            .when(disabled, |this| this.text_color(theme.muted_foreground))
            .when(!disabled, |this| {
                this.on_click(move |ev, window, cx| on_click(ev, window, cx))
            })
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_x_2()
                    .when_some(icon, |this, icon| {
                        this.child(
                            Icon::new(icon)
                                .size_5()
                                .text_color(if active {
                                    theme.foreground
                                } else {
                                    theme.muted_foreground
                                })
                                .mt(px(1.)),
                        )
                    })
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w(px(0.))
                            .gap(px(1.))
                            .child(
                                div()
                                    .text_sm()
                                    .when(active, |this| this.font_weight(FontWeight::MEDIUM))
                                    .truncate()
                                    .child(title),
                            )
                            .when_some(meta, |this, meta| {
                                this.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .truncate()
                                        .child(meta),
                                )
                            }),
                    )
                    .when_some(badge, |this, count| this.child(Badge::new().count(count)))
                    .when_some(dot, |this, color| {
                        this.child(div().size(px(7.)).rounded_full().bg(color).mt(px(5.)))
                    }),
            )
    }
}

impl Collapsible for RailItem {
    fn collapsed(mut self, collapsed: bool) -> Self {
        self.collapsed = collapsed;
        self
    }

    fn is_collapsed(&self) -> bool {
        self.collapsed
    }
}

/// 根视图：三栏容器的持有者，订阅 `AppState` 以在状态变化时重渲染。
struct RootView {
    state: Entity<AppState>,
}

impl RootView {
    fn new(state: Entity<AppState>, cx: &mut Context<Self>) -> Self {
        cx.observe(&state, |_, _, cx| cx.notify()).detach();
        Self { state }
    }
}

impl Render for RootView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.state.read(cx);
        let state_entity = self.state.clone();
        let theme = cx.theme();

        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            // 三栏可拖拽工作区（左：流水线 / 中：阅读区 / 右：出处面板）。
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(
                        h_resizable("workspace")
                            .child(
                                resizable_panel()
                                    .size(px(264.))
                                    .size_range(px(224.)..px(400.))
                                    .child(render_left_rail(&state, &state_entity, cx)),
                            )
                            .child(resizable_panel().child(render_center(&state, cx)))
                            .child(
                                resizable_panel()
                                    .size(px(300.))
                                    .size_range(px(250.)..px(420.))
                                    .child(render_source_panel(&state, cx)),
                            ),
                    ),
            )
            .child(render_status_bar(&state, cx))
    }
}

/// 左侧栏：品牌 + 状态流水线 + 素材序列（gpui-kit `Sidebar`）。
fn render_left_rail(
    state: &AppState,
    state_entity: &Entity<AppState>,
    cx: &App,
) -> impl IntoElement {
    // 状态流水线：「全部」+ 四个状态，各带计数徽章。
    let mut filters = vec![RailItem::filter(
        IconName::List,
        "全部",
        state.count_for(None),
        state.filter.is_none(),
        state_entity,
        None,
    )];
    for s in MaterialState::all() {
        let s = *s;
        let icon = match s {
            MaterialState::Inbox => IconName::Inbox,
            MaterialState::Organizing => IconName::Layers,
            MaterialState::Linked => IconName::Link,
            MaterialState::Archived => IconName::Archive,
        };
        filters.push(RailItem::filter(
            icon,
            s.label(),
            state.count_for(Some(s)),
            state.filter == Some(s),
            state_entity,
            Some(s),
        ));
    }

    // 素材序列：双行项（来源图标 + 标题 + 来源·时间 + 状态点），
    // 多行正文永远不会进列表——摘要在中栏阅读区出现。
    let materials: Vec<RailItem> = state
        .visible()
        .into_iter()
        .map(|idx| {
            RailItem::material(
                &state.materials[idx],
                idx,
                state.selected == Some(idx),
                state_entity,
                cx,
            )
        })
        .collect();

    let theme = cx.theme();
    Sidebar::new("main-sidebar")
        .collapsible(SidebarCollapsible::None)
        .w_full()
        .header(render_brand(cx))
        .child(SidebarGroup::new("WORKFLOW").children(filters))
        .child(
            SidebarGroup::new(format!("MATERIALS · {}", state.visible().len())).children(
                if materials.is_empty() {
                    vec![RailItem::hint("这个状态下还没有素材")]
                } else {
                    materials
                },
            ),
        )
        .footer(SidebarFooter::new().child(
            v_flex()
                .gap_1()
                .child(
                    Button::new("quick-capture")
                        .primary()
                        .w_full()
                        .icon(IconName::Plus)
                        .label("快速收集")
                        .on_click(|_, _, _| {}),
                )
                .child(
                    h_flex()
                        .justify_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("⌥ Space 全局唤起"),
                        ),
                ),
        ))
}

/// 品牌区：「一叠卡片」图标 + 无相笔记字标。
fn render_brand(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    h_flex()
        .items_center()
        .gap_2()
        .w_full()
        .child(render_logo_mark(cx))
        .child(
            v_flex()
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::BOLD)
                        .child("无相笔记"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("EmptyNotes · 文献工作台"),
                ),
        )
}

/// 品牌标记：「一叠卡片」（2026-10-16 由「li」合字重制）——顶卡=朱砂（当前正在整理的卡），
/// 下方两条线=叠在下面的其余卡片；与 Card-native 定位一致，图标即一叠 Zettelkasten 卡片。
/// 渲染 assets/logo/logo-mark-bare.svg（裸标记版，无底色）。
/// gpui 的 svg 元素配 text_color 时整图单色重绘，故跟随主题前景色：
/// 浅色主题呈墨色、深色主题呈纸白，counter 保持透明。
fn render_logo_mark(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    svg()
        .path("logo/logo-mark-bare.svg")
        .text_color(theme.foreground)
        .size(px(24.))
        .flex_shrink_0()
}

/// 中间栏：思考区（阅读 / 编辑 + 工具栏 + 三问引导）。
fn render_center(state: &AppState, cx: &App) -> impl IntoElement {
    match state.selected.and_then(|i| state.materials.get(i)) {
        None => render_empty_center(cx),
        Some(m) => {
            let m = m.clone();
            v_flex()
                .size_full()
                .bg(cx.theme().background)
                .child(render_reader_header(&m, cx))
                .child(render_toolbar(cx))
                .child(
                    // 阅读列：衬线 + 限行宽 + 居中，像一页摊开的纸。
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .justify_center()
                                .px_8()
                                .py_6()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(READING_MEASURE))
                                        .gap(px(30.))
                                        .font_family(READING_FONT)
                                        .text_lg()
                                        .line_height(rems(1.75))
                                        .children(m.content.split("\n\n").map(|para| {
                                            div().child(para.to_string())
                                        }))
                                        .when(m.needs_processing(), |this| {
                                            this.child(render_pending_callout(&m, cx))
                                        }),
                                ),
                        ),
                )
        }
    }
}

/// 阅读区头部：标题（衬线）+ 「本文来自」来源行。
fn render_reader_header(m: &Material, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    v_flex()
        .px_6()
        .pt_5()
        .pb_3()
        .gap_1()
        .border_b_1()
        .border_color(theme.border)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .font_family(READING_FONT)
                        .text_2xl()
                        .font_weight(FontWeight::BOLD)
                        .child(m.title.clone()),
                )
                .child(
                    Icon::new(IconName::Link)
                        .size_5()
                        .text_color(theme.muted_foreground),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "本文来自 · {} · {}",
                    m.source_display(),
                    short_time(&m.created_at)
                )),
        )
}

/// 工具栏：Zettelkasten 原子化四步（切分 / 标注 / 编号 / 关联）。
/// 图标 + 短标签的 ghost 按钮，不做大型彩色按钮。
fn render_toolbar(cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let tools: [(&'static str, IconName); 4] = [
        ("切分", IconName::Scissors),
        ("标注", IconName::Pencil),
        ("编号", IconName::Hash),
        ("关联", IconName::Link),
    ];

    Toolbar::new("zk-toolbar")
        .child(
            ToolbarGroup::new("zk-actions").children(tools.iter().map(|(label, icon)| {
                Button::new(format!("tool-{}", label))
                    .ghost()
                    .icon(*icon)
                    .label(*label)
                    .on_click(|_, _, _| {})
            })),
        )
        .content(
            h_flex()
                .flex_1()
                .justify_end()
                .items_center()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("先切分，再标注，后编号，终关联"),
                ),
        )
}

/// 中间空状态。
fn render_empty_center(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .flex_1()
        .size_full()
        .items_center()
        .justify_center()
        .gap_4()
        .bg(theme.background)
        .child(
            div()
                .p_4()
                .rounded_full()
                .bg(theme.muted)
                .child(
                    Icon::new(IconName::Inbox)
                        .size(px(32.))
                        .text_color(theme.muted_foreground),
                ),
        )
        .child(
            v_flex()
                .items_center()
                .gap_1()
                .child(
                    div()
                        .text_base()
                        .text_color(theme.foreground)
                        .child("从左侧选择一条素材"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("或按 ⌥ Space 快速收集，把新材料放进来"),
                ),
        )
}

/// 「待处理的念头」引导框：临时 / 整理中状态的素材，正文之后显示三问。
/// 朱砂只在这里以提醒的身份出现——它是注意力资源，不是装饰。
fn render_pending_callout(m: &Material, cx: &App) -> impl IntoElement {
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
                    Tag::new().with_variant(TagVariant::Secondary).child(if m.state
                        == MaterialState::Inbox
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

/// 右侧栏：出处与关联面板。
fn render_source_panel(state: &AppState, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let selected = state.selected.and_then(|i| state.materials.get(i));

    let panel = v_flex()
        .size_full()
        .bg(theme.background)
        .border_l_1()
        .border_color(theme.border);

    match selected {
        None => panel
            .items_center()
            .justify_center()
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("选中素材后，这里显示来源与关联。"),
            ),
        Some(m) => {
            let m = m.clone();
            let ink = cinnabar(theme);
            panel
                .child(
                    h_flex()
                        .items_center()
                        .h_10()
                        .px_4()
                        .border_b_1()
                        .border_color(theme.border)
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("出处"),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .p_4()
                                .gap_6()
                                // ── 出处：来源类型 · 标题 · 链接 · 捕获时间
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    div()
                                                        .p(px(6.))
                                                        .rounded(px(4.))
                                                        .bg(theme.muted)
                                                        .child(
                                                            Icon::new(m.source_icon())
                                                                .size_5()
                                                                .text_color(theme.foreground),
                                                        ),
                                                )
                                                .child(
                                                    v_flex()
                                                        .min_w(px(0.))
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .truncate()
                                                                .child(m.source_display()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child(format!(
                                                                    "{} · {}",
                                                                    m.source_kind.label(),
                                                                    m.created_at
                                                                )),
                                                        ),
                                                ),
                                        )
                                        .when_some(m.source_url.clone(), |this, url| {
                                            this.child(
                                                h_flex()
                                                    .items_center()
                                                    .gap_1()
                                                    .child(
                                                        Icon::new(IconName::Globe)
                                                            .size_5()
                                                            .text_color(theme.link),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(theme.link)
                                                            .truncate()
                                                            .child(url),
                                                    ),
                                            )
                                        }),
                                )
                                // ── 选中内容：朱砂引线，与原创卡片区分
                                .when_some(m.excerpt.clone(), |this, excerpt| {
                                    this.child(
                                        v_flex()
                                            .gap_2()
                                            .child(panel_label("选中内容", cx))
                                            .child(
                                                div()
                                                    .border_l_2()
                                                    .border_color(ink)
                                                    .pl_3()
                                                    .font_family(READING_FONT)
                                                    .text_sm()
                                                    .italic()
                                                    .line_height(rems(1.6))
                                                    .text_color(theme.muted_foreground)
                                                    .child(excerpt),
                                            ),
                                    )
                                })
                                // ── 标签
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(panel_label("标签", cx))
                                        .child(
                                            h_flex()
                                                .flex_wrap()
                                                .gap_1()
                                                .when(m.tags.is_empty(), |this| {
                                                    this.child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(theme.muted_foreground)
                                                            .child("（暂无标签）"),
                                                    )
                                                })
                                                .children(m.tags.iter().map(|t| {
                                                    Tag::new()
                                                        .with_variant(TagVariant::Secondary)
                                                        .child(format!("#{}", t))
                                                }))
                                                .child(
                                                    Button::new("add-tag")
                                                        .ghost()
                                                        .icon(IconName::Plus)
                                                        .on_click(|_, _, _| {}),
                                                ),
                                        ),
                                )
                                // ── 相关卡片：标题 + 关联理由 + 关系强度
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(panel_label("相关笔记", cx))
                                        .when(m.related.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme.muted_foreground)
                                                    .child("（尚未关联）"),
                                            )
                                        })
                                        .children(m.related.iter().map(|r| {
                                            v_flex()
                                                .gap(px(1.))
                                                .child(
                                                    h_flex()
                                                        .justify_between()
                                                        .gap_2()
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .truncate()
                                                                .child(r.title.clone()),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .flex_shrink_0()
                                                                .child(format!(
                                                                    "相关度 {}%",
                                                                    r.strength
                                                                )),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(r.reason.clone()),
                                                )
                                        }))
                                        .when(m.related.len() > 3, |this| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.link)
                                                    .child(format!(
                                                        "查看更多 {} 条",
                                                        m.related.len() - 3
                                                    )),
                                            )
                                        }),
                                ),
                        ),
                )
                // 一键生成文章：有相关卡片时才作为主操作，否则安静出现。
                .child(
                    div()
                        .p_4()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(
                            if m.related.is_empty() {
                                Button::new("gen-article")
                                    .ghost()
                                    .w_full()
                                    .icon(IconName::Sparkles)
                                    .label("一键生成文章")
                                    .on_click(|_, _, _| {})
                            } else {
                                Button::new("gen-article")
                                    .primary()
                                    .w_full()
                                    .icon(IconName::Sparkles)
                                    .label("一键生成文章")
                                    .on_click(|_, _, _| {})
                            },
                        ),
                )
        }
    }
}

/// 面板小标题。
fn panel_label(text: &str, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    div()
        .text_xs()
        .text_color(theme.muted_foreground)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_string())
}

/// 状态点颜色：临时=朱砂（待处理提醒）、整理中=赭石、已连接=黛蓝、已归档=暖灰。
/// 状态变化以细微标记表达，不给整卡染色。
fn state_color(state: MaterialState, theme: &gpui_kit::component::theme::Theme) -> Hsla {
    match state {
        MaterialState::Inbox => theme.danger,
        MaterialState::Organizing => theme.warning,
        MaterialState::Linked => theme.info,
        MaterialState::Archived => theme.muted_foreground,
    }
}

/// 朱砂：主题里映射在 danger 位——只用于待处理提醒、引线与链接。
fn cinnabar(theme: &gpui_kit::component::theme::Theme) -> Hsla {
    theme.danger
}

/// "2026-10-14 09:12" → "10-14 09:12"（列表与来源行用，去掉年份）。
fn short_time(created_at: &str) -> String {
    created_at
        .strip_prefix("20")
        .and_then(|s| s.split_once('-'))
        .map(|(_, rest)| rest.to_string())
        .unwrap_or_else(|| created_at.to_string())
}

/// 底部状态栏（gpui-kit `StatusBar`）。
fn render_status_bar(state: &AppState, cx: &App) -> impl IntoElement {
    let theme = cx.theme();
    let filter_label = match state.filter {
        None => "全部",
        Some(s) => s.label(),
    };
    let selected_title = state
        .selected
        .and_then(|i| state.materials.get(i))
        .map(|m| m.title.clone())
        .unwrap_or_else(|| "未选择素材".to_string());
    let pending = state.count_for(Some(MaterialState::Inbox));

    StatusBar::new()
        .left(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "共 {} 条 · 待处理 {}",
                    state.materials.len(),
                    pending
                )),
        )
        .left(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("当前过滤 · {}", filter_label)),
        )
        .right(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("当前素材 · {}", selected_title)),
        )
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
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            "logo/logo-mark-bare.svg" => Ok(Some(Cow::Borrowed(include_bytes!(
                "../assets/logo/logo-mark-bare.svg"
            )))),
            _ => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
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

            let inbox_dir = PathBuf::from("data/inbox");
            let state = cx.new(|_| AppState::new(&inbox_dir));

            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("无相笔记 EmptyNotes".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                cx,
                |_, cx| cx.new(|cx| RootView::new(state.clone(), cx)),
            )
            .expect("failed to open EmptyNotes window");
        });
}
