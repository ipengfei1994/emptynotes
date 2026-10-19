//! 无相笔记 (EmptyNotes) — 主界面入口：三栏「文献工作台」。
//!
//! 设计系统（依据项目 PRD §5.0 与桌面《UI 设计方案》）：
//! - 主题 `themes/emptynotes.json`：纸白 `#FAF9F6` / 墨 `#1C1B1A` /
//!   朱砂 `#B5443A` / 暖灰白 `#E8E4DC`；深色为深墨 `#16161A` + 米白。
//!   朱砂是稀缺的注意力资源——只用于待处理提醒、引线与链接，不做装饰。
//! - 排版：界面文字用系统无衬线；阅读区用衬线（Noto Serif SC，思源宋体同源），
//!   18px / 行高 1.75 / 行宽 ≤ 700px（约 38 个汉字）。
//! - 左栏 = 处理流水线（WORKFLOW 状态筛选 + CARDS 卡片序列），不是文件导航；
//! - 中栏 = 思考区：阅读 + 原子化四步（切分/标注/编号/关联）+ 三问引导框；
//! - 右栏 = 出处与关联：来源、选中摘录、标签、相关卡片（关系 + 理由）。
//!
//! 组件全部来自 gpui-kit 0.7.3（Sidebar / Toolbar / StatusBar / h_resizable /
//! Badge / Tag）；卡片列表行为实现 `SidebarItem` 的自定义双行项。
//!
//! **根模型**：本应用直接消费 [`Card`](emptynotes::card::Card)——它是全仓库唯一实体
//! （迁移第二步，PRD §7）。左栏的「卡片」与「筛选器」都是卡（Interface 卡），中栏是卡的
//! 全幅展开态，正是「一切皆是卡片」在界面层的落地。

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
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::toolbar::{Toolbar, ToolbarGroup};
use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::component::{ActiveTheme, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::assets::{AllAssets, IconName};
use gpui::{
    ClickEvent, Div, FontWeight, Hsla, InteractiveElement, MouseButton, MouseDownEvent,
    PathBuilder, Point, Stateful, StatefulInteractiveElement, TitlebarOptions, Window, App,
    ElementId, Render, canvas,
};

use chrono::{DateTime, Utc};

use emptynotes::card::{
    Assembly, AssemblyKind, Block, BlockKind, Card, CardKind, CardStatus, Link, Operator,
    Provenance, RelationKind, SourceKind,
};
use emptynotes::id::NoteId;
use emptynotes::storage::json::assemblies::{load_assemblies, save_assemblies};
use emptynotes::ui::card_view::{CardRow, CardView};

/// 阅读区衬线字体：Noto Serif SC（思源宋体同源，已随系统安装）。
/// 界面控制区保持系统无衬线，两者分工即「纸上书房」的排版语言。
const READING_FONT: &str = "Noto Serif SC";
/// 正文行宽上限（px）：18px 汉字 × 约 38 字（设计稿 36–42 字）。
const READING_MEASURE: f32 = 700.;

/// 正在拖拽建立的关系边：从源卡片的连接点出发，跟随鼠标。
#[derive(Clone)]
struct DraggingLink {
    source_idx: usize,
    /// 连接点中心（窗口坐标）。
    start: Point<gpui::Pixels>,
    /// 当前鼠标位置（窗口坐标）。
    current: Point<gpui::Pixels>,
}

/// 拖拽释放后的待确认动作：三种组合意图（乐高「组合动作」）。
///
/// 拖卡 → 卡释放后不直接建边，先问意图：**建立关系 / 组成结构 / 加入文章**。
/// 三种意图分别对应算子 Connect / Aggregate / Reference——意图即算子选择，
/// 这个枚举就是「算子面板」的第一个实例。系统给建议，用户做决定。
#[derive(Clone)]
enum PendingAction {
    /// 第一步：意图三选一（源卡 → 目标卡已确定）。
    Intent {
        source_idx: usize,
        target_idx: usize,
    },
    /// 建立关系（Connect）：两卡保持独立，写一条带语义 + 理由的边。
    Link {
        source_idx: usize,
        target_idx: usize,
        rel: RelationKind,
    },
    /// 组成结构（Aggregate）：源 + 目标加入同一组合。
    /// `target` = 已选工作区的下标；`None` 表示新建（名字取自名称输入框）。
    Group {
        source_idx: usize,
        target_idx: usize,
        target: Option<usize>,
    },
    /// 加入文章（Reference）：源卡被文章引用（永不复制）。
    /// `target` = 已选文章的下标；`None` 表示新建文章。
    Cite {
        source_idx: usize,
        target: Option<usize>,
    },
}

/// 中栏视图模式：阅读态（卡片全幅展开）⇄ 关系态（卡片场，L4）。
/// 位置是布局状态——切换视图不改变卡片内容与选中项。
#[derive(Clone, Copy, PartialEq, Eq)]
enum CenterView {
    /// 阅读态：当前卡片全幅展开（L3 Expand 态）。
    Read,
    /// 关系态：当前卡片居中，出边/入边以卫星卡片围绕（L4 卡片场）。
    Relation,
}

/// 工作区状态：被渲染、被交互的单一数据源（直接持有 `Card` 序列）。
struct AppState {
    /// 当前工作区里的全部卡片。
    cards: Vec<Card>,
    /// 全部组合（Assembly）：工作区 / 文章。只引用卡片，不拥有。
    assemblies: Vec<Assembly>,
    /// 组合的存储路径（单文件 JSON）。
    assemblies_path: PathBuf,
    /// 选中的卡片在 `cards` 中的下标。
    selected: Option<usize>,
    /// 当前状态过滤；`None` 表示「全部」。
    filter: Option<CardStatus>,
    /// 中栏当前视图：阅读 / 关系（卡片场）。
    center_view: CenterView,
    /// 关系连线拖拽中状态。
    dragging_link: Option<DraggingLink>,
    /// 拖拽释放后的待确认动作（意图分派状态机）。
    pending: Option<PendingAction>,
    /// 「为什么连接」理由输入框状态。
    link_why_state: gpui::Entity<InputState>,
    /// 新建组合（工作区 / 文章）的名称输入框状态。
    assembly_name_state: gpui::Entity<InputState>,
}

impl AppState {
    fn new(
        window: &mut Window,
        cx: &mut gpui::Context<Self>,
        inbox_dir: &Path,
        assemblies_path: &Path,
    ) -> Self {
        let mut cards = load_cards(inbox_dir);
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
        // 新收集的排在前，符合「临时队列」直觉。
        cards.sort_by(|a, b| b.created.cmp(&a.created));

        // 组合同样去重（磁盘优先）。
        let mut assemblies = load_assemblies(assemblies_path);
        assemblies.extend(seed_assemblies());
        let mut seen_asm: Vec<NoteId> = Vec::new();
        assemblies.retain(|a| {
            if seen_asm.iter().any(|id| id == &a.id) {
                false
            } else {
                seen_asm.push(a.id.clone());
                true
            }
        });

        Self {
            cards,
            assemblies,
            assemblies_path: assemblies_path.to_path_buf(),
            selected: None,
            filter: None,
            center_view: CenterView::Read,
            dragging_link: None,
            pending: None,
            link_why_state: cx.new(|cx| {
                InputState::new(window, cx).placeholder("为什么这样连接？")
            }),
            assembly_name_state: cx.new(|cx| {
                InputState::new(window, cx).placeholder("新组合的名字")
            }),
        }
    }

    /// 当前过滤下可见卡片的下标。
    fn visible(&self) -> Vec<usize> {
        self.cards
            .iter()
            .enumerate()
            .filter(|(_, c)| self.filter.map_or(true, |f| c.status == f))
            .map(|(i, _)| i)
            .collect()
    }

    fn count_for(&self, state: Option<CardStatus>) -> usize {
        match state {
            None => self.cards.len(),
            Some(s) => self.cards.iter().filter(|c| c.status == s).count(),
        }
    }

    /// 切换中栏视图（阅读 / 关系）。位置是布局状态，不改动卡片内容或选中项。
    fn set_center_view(&mut self, view: CenterView) {
        self.center_view = view;
    }

    /// 开始拖拽一条关系边：源卡片为 `source_idx`。
    fn start_link(&mut self, source_idx: usize, start: Point<gpui::Pixels>) {
        self.dragging_link = Some(DraggingLink {
            source_idx,
            start,
            current: start,
        });
        self.pending = None;
    }

    /// 更新拖拽中关系边的当前端点。
    fn move_link(&mut self, current: Point<gpui::Pixels>) {
        if let Some(drag) = &mut self.dragging_link {
            drag.current = current;
        }
    }

    /// 释放到目标卡片：进入意图三选一，不预设立场。
    ///
    /// 拖放只是手势，含义由用户随后的选择决定（系统给建议，用户做决定）。
    fn drop_action(&mut self, target_idx: usize) {
        if let Some(drag) = self.dragging_link.take() {
            self.pending = Some(PendingAction::Intent {
                source_idx: drag.source_idx,
                target_idx,
            });
            self.selected = Some(target_idx);
        }
    }

    /// 用户选定意图：Intent → Link / Group / Cite。
    fn choose_intent(&mut self, action: PendingAction) {
        self.pending = Some(action);
    }

    /// 取消拖拽或待确认动作，清空名称输入框。
    fn cancel_action(&mut self, window: &mut Window, cx: &mut App) {
        self.dragging_link = None;
        self.pending = None;
        self.assembly_name_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 设置待确认关系语义（Link 分支）。
    fn set_pending_relation(&mut self, rel: RelationKind) {
        if let Some(PendingAction::Link { rel: r, .. }) = &mut self.pending {
            *r = rel;
        }
    }

    /// Aggregate 分支：选定 / 取消选定一个已有工作区。
    fn set_group_target(&mut self, idx: Option<usize>) {
        if let Some(PendingAction::Group { target, .. }) = &mut self.pending {
            *target = idx;
        }
    }

    /// Reference 分支：选定 / 取消选定一个已有文章。
    fn set_cite_target(&mut self, idx: Option<usize>) {
        if let Some(PendingAction::Cite { target, .. }) = &mut self.pending {
            *target = idx;
        }
    }

    /// 确认建立关系（Connect 算子）：把 Link 写入源卡片。
    fn confirm_link(&mut self, window: &mut Window, cx: &mut App) {
        let why = self.link_why_state.read(cx).value().to_string();
        let why = if why.trim().is_empty() {
            None
        } else {
            Some(why)
        };
        if let Some(PendingAction::Link {
            source_idx,
            target_idx,
            rel,
        }) = self.pending.take()
        {
            let target_id = self.cards.get(target_idx).map(|c| c.id.clone());
            if let (Some(src), Some(target_id)) = (self.cards.get_mut(source_idx), target_id) {
                Operator::apply_connect(src, target_id, rel, why, Utc::now());
            }
        }
        self.link_why_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 确认组成结构（Aggregate 算子）：源 + 目标加入同一组合。
    ///
    /// 名字非空 → 新建工作区；否则加入已选工作区。两者皆无则不动。
    fn confirm_group(&mut self, window: &mut Window, cx: &mut App) {
        let name = self.assembly_name_state.read(cx).value().to_string();
        let name = name.trim().to_string();
        if let Some(PendingAction::Group {
            source_idx,
            target_idx,
            target,
        }) = self.pending.take()
        {
            let now = Utc::now();
            let source_id = self.cards.get(source_idx).map(|c| c.id.clone());
            let target_id = self.cards.get(target_idx).map(|c| c.id.clone());
            if let (Some(source_id), Some(target_id)) = (source_id, target_id) {
                let asm_idx = if !name.is_empty() {
                    // 新建工作区（围绕的问题暂缺，留空待补）。
                    let id = NoteId::Timestamp(format!("asm-{}", now.timestamp_millis()));
                    self.assemblies
                        .push(Assembly::workspace(id, name.clone(), None, now));
                    Some(self.assemblies.len() - 1)
                } else {
                    target
                };
                if let Some(asm) = asm_idx.and_then(|i| self.assemblies.get_mut(i)) {
                    Operator::apply_aggregate(asm, &[source_id, target_id], now);
                    self.persist_assemblies();
                }
            }
        }
        self.assembly_name_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 确认加入文章（Reference 算子）：源卡被文章引用（不复制）。
    fn confirm_cite(&mut self, window: &mut Window, cx: &mut App) {
        let name = self.assembly_name_state.read(cx).value().to_string();
        let name = name.trim().to_string();
        if let Some(PendingAction::Cite { source_idx, target }) = self.pending.take() {
            let now = Utc::now();
            let source_id = self.cards.get(source_idx).map(|c| c.id.clone());
            if let Some(source_id) = source_id {
                let asm_idx = if !name.is_empty() {
                    let id = NoteId::Timestamp(format!("asm-{}", now.timestamp_millis()));
                    self.assemblies.push(Assembly::article(id, name.clone(), now));
                    Some(self.assemblies.len() - 1)
                } else {
                    target
                };
                if let Some(asm) = asm_idx.and_then(|i| self.assemblies.get_mut(i)) {
                    Operator::apply_reference(asm, source_id, now);
                    self.persist_assemblies();
                }
            }
        }
        self.assembly_name_state
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// 组合落盘（单文件整体覆写）。失败静默——MVP 不阻断交互。
    fn persist_assemblies(&self) {
        let _ = save_assemblies(&self.assemblies_path, &self.assemblies);
    }

    /// 选中卡片所在的所有组合（右栏「所在组合」区）。
    fn assemblies_containing(&self, card_id: &NoteId) -> Vec<usize> {
        self.assemblies
            .iter()
            .enumerate()
            .filter(|(_, a)| a.contains(card_id))
            .map(|(i, _)| i)
            .collect()
    }
}

/// 从磁盘加载某个目录下的所有 card JSON（inbox / archive 等）。
///
/// 解析失败的文件（例如旧版 Zettel 格式）会被静默跳过，不阻断启动。
fn load_cards(dir: &Path) -> Vec<Card> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Ok(data) = fs::read_to_string(&path) {
                    if let Ok(card) = serde_json::from_str::<Card>(&data) {
                        out.push(card);
                    }
                }
            }
        }
    }
    out
}

/// 把 "2026-10-14 09:12" 解析为 UTC 时间（播种数据用，保序）。
fn seed_time(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_str(&format!("{} +0000", s), "%Y-%m-%d %H:%M %z")
        .map(|dt| dt.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

/// 一批精心构造的演示卡片，用于展示出处 / 标签 / 关联等文献管理特性。
/// 标题保持简短——侧栏列表是单行主标题，长标题会被裁掉。
///
/// 链接（解剖标记 #6）在此预先织入一张小型网络：阅读 ↔ 深度工作、随笔 → 阅读、
/// 口述 → 随笔——让右栏「相关卡片」在 Phase C（关系连线）落地前就有真实内容可展示。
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

/// 演示用组合（Assembly）：一个工作区 + 一篇文章，引用上面的种子卡。
///
/// 组合不拥有卡片——这里只存 ID 引用；卡片退出组合，内容与关系不受影响。
fn seed_assemblies() -> Vec<Assembly> {
    let mut workspace = Assembly::workspace(
        NoteId::Timestamp("asm-seed-workspace".into()),
        "理解如何发生",
        Some("理解是如何发生的？".into()),
        seed_time("2026-10-15 09:00"),
    );
    workspace.add_card(NoteId::Timestamp("seed-reading".into()), seed_time("2026-10-15 09:00"));
    workspace.add_card(NoteId::Timestamp("seed-deepwork".into()), seed_time("2026-10-15 09:00"));

    let mut article = Assembly::article(
        NoteId::Timestamp("asm-seed-article".into()),
        "论深度阅读的养成",
        seed_time("2026-10-15 09:30"),
    );
    article.add_card(NoteId::Timestamp("seed-reading".into()), seed_time("2026-10-15 09:30"));

    vec![workspace, article]
}

/// 左栏行：过滤器与卡片列表共用的一种行形态。
///
/// 实现 `SidebarItem` 后可直接作为 `SidebarGroup` 的子项——保留侧栏的分组
/// 标签、折叠语义与主题联动，同时获得双行卡片项（标题 + 来源·ID）的密度。
#[derive(Clone)]
struct RailItem {
    icon: Option<IconName>,
    /// 主行文字。
    title: String,
    /// 副行文字（卡片行：来源 · ID）；`None` 表示单行（过滤器）。
    meta: Option<String>,
    /// 计数徽章（过滤器行）。
    badge: Option<usize>,
    /// 状态点颜色（卡片行）。
    dot: Option<Hsla>,
    active: bool,
    disabled: bool,
    on_click: Rc<dyn Fn(&gpui::ClickEvent, &mut Window, &mut App)>,
    collapsed: bool,
}

impl RailItem {
    /// 状态流水线中的一行过滤器（图标 + 名称 + 计数徽章）。
    fn filter(
        icon: IconName,
        label: &'static str,
        count: usize,
        active: bool,
        state_entity: &gpui::Entity<AppState>,
        target: Option<CardStatus>,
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
}

impl RailItem {
    /// 实际渲染为单一具体类型 `Stateful<Div>`（`.id()` 把 `Div` 包成 `Stateful<Div>`），
    /// 供 `RailEntry` 在 `match` 两个分支时统一返回类型——两个分支都返回 `Stateful<Div>`。
    fn element(self, id: ElementId, theme: &Theme) -> Stateful<Div> {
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

/// 左栏统一条目类型：把「过滤器（RailItem）」与「卡片（CardRow）」封进一个枚举，
/// 以满足 gpui-kit `Sidebar<E>` 单一泛型参数的约束——同一 Sidebar 下所有分组必须同类型。
/// 两个分支各自保持纯粹形态（RailItem 不画卡、CardRow 不画过滤器），这里只做分发，
/// 避免 switch 上帝组件，也把「界面卡也是卡」落在代码上（过滤器即一张 Interface 卡）。
#[derive(Clone)]
enum RailEntry {
    Filter(RailItem),
    Card {
        row: CardRow,
        idx: usize,
        state_entity: gpui::Entity<AppState>,
    },
}

impl SidebarItem for RailEntry {
    fn render(
        self,
        id: impl Into<ElementId>,
        _window: &mut Window,
        cx: &mut App,
    ) -> impl gpui::IntoElement {
        let theme = cx.theme();
        match self {
            RailEntry::Filter(inner) => inner.element(id.into(), &theme),
            RailEntry::Card {
                row,
                idx,
                state_entity,
            } => {
                let entity = state_entity.clone();
                row.element(id.into(), &theme)
                    .can_drop(|value, _, _| value.is::<LinkDragSource>())
                    .on_drop(move |src: &LinkDragSource, _window, cx| {
                        if src.source_idx != idx {
                            entity.update(cx, |state, cx| {
                                state.drop_action(idx);
                                cx.notify();
                            });
                        }
                    })
            }
        }
    }
}

impl Collapsible for RailEntry {
    fn collapsed(self, collapsed: bool) -> Self {
        match self {
            RailEntry::Filter(inner) => RailEntry::Filter(inner.collapsed(collapsed)),
            RailEntry::Card {
                row,
                idx,
                state_entity,
            } => RailEntry::Card {
                row: row.collapsed(collapsed),
                idx,
                state_entity,
            },
        }
    }

    fn is_collapsed(&self) -> bool {
        match self {
            RailEntry::Filter(inner) => inner.is_collapsed(),
            RailEntry::Card { row, .. } => row.is_collapsed(),
        }
    }
}

/// 拖拽时携带的数据：源卡片下标。
#[derive(Clone)]
struct LinkDragSource {
    source_idx: usize,
}

/// 拖拽过程中显示的幽灵视图：一个小朱砂点。
struct LinkDragView;

impl Render for LinkDragView {
    fn render(&mut self, _window: &mut Window, cx: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
        div()
            .size(px(10.))
            .rounded_full()
            .bg(cinnabar(cx.theme()))
            .shadow_sm()
    }
}

/// 卡片右上角的连接点：拖拽它开始建立关系边。
fn link_handle(
    source_idx: usize,
    state_entity: &gpui::Entity<AppState>,
    theme: &Theme,
) -> Stateful<Div> {
    let entity = state_entity.clone();
    let entity_move = state_entity.clone();
    div()
        .id(format!("link-handle-{}", source_idx))
        .size(px(10.))
        .rounded_full()
        .bg(cinnabar(theme))
        .cursor(gpui::CursorStyle::Crosshair)
        .on_drag(LinkDragSource { source_idx }, move |_, _, window, cx| {
            entity.update(cx, |state, cx| {
                state.start_link(source_idx, window.mouse_position());
                cx.notify();
            });
            cx.new(|_| LinkDragView)
        })
        .on_drag_move::<LinkDragSource>(move |ev, _window, cx| {
            entity_move.update(cx, |state, cx| {
                state.move_link(ev.event.position);
                cx.notify();
            });
        })
}

/// 根视图：三栏容器的持有者，订阅 `AppState` 以在状态变化时重渲染。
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

        // 界面连续统 L5：整个窗口 = 一张 Structure 卡的全幅展开。
        // 窗口之外是「书桌」（中性底 theme.muted），窗口之内是一张带边框/圆角/投影的纸卡；
        // 标题栏即卡头，三栏工作区即卡身，状态栏即卡脚。朱砂只在连接点/待处理处出现。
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
                            // 卡头：品牌 + 窗口控件（也是拖拽区）
                            .child(render_title_bar(cx))
                            // 卡身：三栏可拖拽工作区（左：流水线 / 中：阅读区 / 右：出处面板）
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
                                            .child(
                                                resizable_panel()
                                                    .child(render_center(&state, &state_entity, cx)),
                                            )
                                            .child(
                                                resizable_panel()
                                                    .size(px(300.))
                                                    .size_range(px(250.)..px(420.))
                                                    .child(render_source_panel(&state, &state_entity, cx)),
                                            ),
                                    ),
                            )
                            // 卡脚：状态栏
                            .child(render_status_bar(&state, cx)),
                    ),
            )
            .when(state.dragging_link.is_some(), |this| {
                this.child(render_drag_overlay(&state, cx))
            })
    }
}

/// 拖拽关系边时的全屏覆盖层：用 canvas 绘制从源卡片连接点到鼠标的临时线。
fn render_drag_overlay(state: &AppState, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let drag = state.dragging_link.clone();
    let ink = cinnabar(theme);
    div()
        .absolute()
        .size_full()
        .child(canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                if let Some(drag) = &drag {
                    let mut builder = PathBuilder::stroke(px(2.));
                    builder.move_to(drag.start);
                    builder.line_to(drag.current);
                    if let Ok(path) = builder.build() {
                        window.paint_path(path, ink);
                    }
                }
            },
        ))
}

/// 左侧栏：品牌 + 状态流水线 + 卡片序列（gpui-kit `Sidebar`）。
fn render_left_rail(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    // 状态流水线：「全部」+ 四个状态，各带计数徽章。
    let mut filters = vec![RailEntry::Filter(RailItem::filter(
        IconName::List,
        "全部",
        state.count_for(None),
        state.filter.is_none(),
        state_entity,
        None,
    ))];
    for s in CardStatus::all() {
        let s = *s;
        let icon = match s {
            CardStatus::Inbox => IconName::Inbox,
            CardStatus::Organizing => IconName::Layers,
            CardStatus::Linked => IconName::Link,
            CardStatus::Archived => IconName::Archive,
        };
        filters.push(RailEntry::Filter(RailItem::filter(
            icon,
            s.label(),
            state.count_for(Some(s)),
            state.filter == Some(s),
            state_entity,
            Some(s),
        )));
    }

    // 卡片序列：以 `CardRow` 渲染（Compress 态的卡片，解剖标记齐全但极简）。
    // 列表里的每个条目都是一张卡——「一切皆是卡片」在左栏的落地。
    // 整条 Sidebar 必须单一泛型参数，故与过滤器统一封进 `RailEntry`。
    let cards: Vec<RailEntry> = if state.visible().is_empty() {
        vec![RailEntry::Card {
            row: CardRow::hint("这个状态下还没有卡片"),
            idx: usize::MAX,
            state_entity: state_entity.clone(),
        }]
    } else {
        state
            .visible()
            .into_iter()
            .map(|idx| {
                let card = state.cards[idx].clone();
                let entity = state_entity.clone();
                RailEntry::Card {
                    row: CardRow::from_card(
                        card,
                        state.selected == Some(idx),
                        Rc::new(move |_, _, app| {
                            app.update_entity(&entity, |s, cx| {
                                s.selected = Some(idx);
                                cx.notify();
                            });
                        }),
                    ),
                    idx,
                    state_entity: state_entity.clone(),
                }
            })
            .collect()
    };

    let theme = cx.theme();
    Sidebar::new("main-sidebar")
        .collapsible(SidebarCollapsible::None)
        .w_full()
        .child(SidebarGroup::new("WORKFLOW").children(filters))
        .child(
            SidebarGroup::new(format!("CARDS · {}", state.visible().len())).children(cards),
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

/// 自定义标题栏（替代被 `appears_transparent` 隐藏的系统标题栏）：
/// - 左侧品牌区可拖拽移动窗口（`start_window_move`）；
/// - 右侧手绘最小化 / 最大化 / 关闭按钮（原生控件已不存在）。
/// 朱砂只留给「关闭」的悬停态，作为唯一的危险操作提示。
fn render_title_bar(cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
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
                .cursor(CursorStyle::OpenHand)
                .on_mouse_down(MouseButton::Left, |_, window, _| {
                    window.start_window_move();
                })
                .child(render_logo_mark(cx))
                .child(
                    v_flex()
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
                                .child("工作区 · Structure 卡"),
                        ),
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

/// 中间栏：思考区（阅读 / 编辑 + 工具栏 + 三问引导）。
fn render_center(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    match state.selected.and_then(|i| state.cards.get(i)) {
        None => render_empty_center(cx),
        Some(m) => {
            let card = m.clone();
            let selected_idx = state.selected.unwrap_or(0);
            let theme = cx.theme();
            v_flex()
                .size_full()
                .bg(theme.background)
                .child(render_toolbar(state, state_entity, cx))
                .child(
                    // 内容列：按当前视图渲染。阅读态=卡片全幅展开（L3 Expand 态）；
                    // 关系态=卡片场（L4，卫星卡围绕中心卡）。连接点常驻右上角。
                    div()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .flex()
                                .justify_center()
                                .px_6()
                                .py_4()
                                .child(
                                    v_flex()
                                        .w_full()
                                        .max_w(px(READING_MEASURE))
                                        .gap(px(20.))
                                        .child(match state.center_view {
                                            // 阅读态：全幅卡片 + 待处理三问引导。
                                            CenterView::Read => div()
                                                .child(CardView::full(card.clone()))
                                                .when(
                                                    matches!(
                                                        card.status,
                                                        CardStatus::Inbox
                                                            | CardStatus::Organizing
                                                    ),
                                                    |this| {
                                                        this.child(render_pending_callout(&card, cx))
                                                    },
                                                ),
                                            // 关系态：卡片场（中心卡 + 卫星卡）。
                                            CenterView::Relation => {
                                                render_relation_view(state, state_entity, &card, cx)
                                            }
                                        }),
                                )
                                .child(
                                    div()
                                        .absolute()
                                        .top_4()
                                        .right_8()
                                        .child(link_handle(selected_idx, state_entity, theme)),
                                ),
                        ),
                )
        }
    }
}

/// 工具栏：Zettelkasten 原子化四步（切分 / 标注 / 编号 / 关联）+ 右侧视图切换（阅读 ⇄ 关系）。
/// 图标 + 短标签的 ghost 按钮，不做大型彩色按钮。
fn render_toolbar(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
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
                .gap_3()
                // 视图切换：阅读态 ⇄ 关系态（卡片场）。
                .child(
                    h_flex()
                        .p(px(2.))
                        .rounded(px(6.))
                        .bg(theme.muted)
                        .gap(px(2.))
                        .child(view_toggle(
                            "阅读",
                            IconName::BookOpen,
                            state.center_view == CenterView::Read,
                            state_entity,
                            CenterView::Read,
                            theme,
                        ))
                        .child(view_toggle(
                            "关系",
                            IconName::Share2,
                            state.center_view == CenterView::Relation,
                            state_entity,
                            CenterView::Relation,
                            theme,
                        )),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child("先切分，再标注，后编号，终关联"),
                ),
        )
}

/// 视图切换单个按钮：胶囊型分段控件的一项。激活态用纸白底 + 前景色文字压在 muted 轨道上。
fn view_toggle(
    label: &'static str,
    icon: IconName,
    active: bool,
    entity: &gpui::Entity<AppState>,
    view: CenterView,
    theme: &Theme,
) -> Stateful<Div> {
    let entity = entity.clone();
    div()
        .id(format!("view-toggle-{}", label))
        .h(px(24.))
        .px_2()
        .flex()
        .items_center()
        .gap_1()
        .rounded(px(5.))
        .cursor(CursorStyle::PointingHand)
        .when(active, |this| this.bg(theme.background).shadow_sm())
        .when(!active, |this| {
            this.hover(|this| this.bg(theme.background.opacity(0.5)))
        })
        .child(
            Icon::new(icon)
                .size_4()
                .text_color(if active {
                    theme.foreground
                } else {
                    theme.muted_foreground
                }),
        )
        .child(
            div()
                .text_xs()
                .text_color(if active {
                    theme.foreground
                } else {
                    theme.muted_foreground
                })
                .child(label),
        )
        .on_click(move |_, _, cx| {
            entity.update(cx, |s, cx| {
                s.set_center_view(view);
                cx.notify();
            });
        })
}

/// 关系视图（L4 卡片场）：当前卡片居中，出边/入边以卫星卡片围绕。
/// 出边 = 本卡 → 他卡（→），入边 = 他卡 → 本卡（←）；点按卫星卡即切换中心卡。
fn render_relation_view(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    card: &Card,
    cx: &App,
) -> Div {
    let theme = cx.theme();

    // 汇总卫星：出边（本卡 links 指向的目标）+ 入边（他人 links 指向本卡的来源）。
    let mut sats: Vec<(RelationKind, bool, Option<String>, Card)> = Vec::new();
    for l in &card.links {
        if let Some(target) = state.cards.iter().find(|c| c.id == l.to) {
            sats.push((l.rel, true, l.why.clone(), target.clone()));
        }
    }
    for c in &state.cards {
        if c.id == card.id {
            continue;
        }
        for l in &c.links {
            if l.to == card.id {
                sats.push((l.rel, false, l.why.clone(), c.clone()));
            }
        }
    }
    let out_n = sats.iter().filter(|(_, o, _, _)| *o).count();
    let in_n = sats.len() - out_n;

    v_flex()
        .w_full()
        .gap(px(12.))
        // 中心卡（焦点）。
        .child(render_focus_card(card, theme))
        // 连接茎：从中心卡垂下的短引线，指向下方卫星场。
        .child(
            h_flex()
                .justify_center()
                .child(div().w(px(2.)).h(px(16.)).rounded_full().bg(theme.border)),
        )
        // 卫星场标题：出 / 入计数。
        .child(
            h_flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.muted_foreground)
                        .child(format!("关系 · 出 {} · 入 {}", out_n, in_n)),
                ),
        )
        // 卫星卡流：空态提示 or 逐条关系卡。
        .when(sats.is_empty(), |this| {
            this.child(
                v_flex()
                    .w_full()
                    .p_6()
                    .items_center()
                    .justify_center()
                    .gap_1()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.foreground)
                            .child("这张卡还没有连接"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("从右上角的连接点拖一条边到别的卡片"),
                    ),
            )
        })
        .children(sats.into_iter().map(|(rel, outgoing, why, target)| {
            render_satellite_card(rel, outgoing, why, target, state_entity, cx)
        }))
}

/// 中心卡：关系视图的焦点，Compress 到身份级（类型 / 状态 / 标题 / ID）。
fn render_focus_card(card: &Card, theme: &Theme) -> impl IntoElement {
    v_flex()
        .w_full()
        .p_4()
        .gap_2()
        .items_center()
        .rounded(px(10.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    Tag::new()
                        .with_variant(TagVariant::Secondary)
                        .child(card.kind.label().to_string()),
                )
                .child(div().size(px(7.)).rounded_full().bg(status_dot(card.status, theme)))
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
                        .child("· 中心"),
                ),
        )
        .child(
            div()
                .font_family(READING_FONT)
                .text_xl()
                .font_weight(FontWeight::BOLD)
                .text_center()
                .child(card.title.clone()),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(short_id(&card.id)),
        )
}

/// 卫星卡：一条关系边的可视化。accent = 关系语义色；出边右箭头、入边左箭头；
/// 点按即把目标卡设为新的中心卡（卡片场导航）。入边加淡底以区分方向。
fn render_satellite_card(
    rel: RelationKind,
    outgoing: bool,
    why: Option<String>,
    target: Card,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let accent = relation_color(rel, theme);
    let entity = state_entity.clone();
    let target_idx = state_entity
        .read(cx)
        .cards
        .iter()
        .position(|c| c.id == target.id);
    let dir_icon = if outgoing {
        IconName::ArrowRight
    } else {
        IconName::ArrowLeft
    };
    let rel_text = if outgoing {
        format!("{} →", rel.label())
    } else {
        format!("← {}", rel.label())
    };

    div()
        .id(format!("sat-{}", short_id(&target.id)))
        .w_full()
        .p_3()
        .rounded(px(8.))
        .border_1()
        .border_color(theme.border)
        .when(!outgoing, |this| this.bg(theme.muted.opacity(0.4)))
        .when(target_idx.is_some(), |this| {
            this.cursor(CursorStyle::PointingHand)
                .hover(|this| this.border_color(accent))
        })
        .when(target_idx.is_none(), |this| this.opacity(0.55))
        .child(
            v_flex()
                .gap(px(3.))
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(dir_icon).size_4().text_color(accent))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(accent)
                                .child(rel_text),
                        )
                        .child(
                            Icon::new(kind_icon_name(&target.kind))
                                .size_4()
                                .text_color(theme.muted_foreground),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .size(px(7.))
                                .rounded_full()
                                .bg(status_dot(target.status, theme)),
                        ),
                )
                .child(div().text_sm().truncate().child(target.title.clone()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(format!(
                            "{} · {}",
                            short_id(&target.id),
                            target.status.label()
                        )),
                )
                .when_some(why, |this, w| {
                    this.child(
                        div()
                            .text_xs()
                            .italic()
                            .text_color(theme.muted_foreground)
                            .child(format!("「{}」", w)),
                    )
                }),
        )
        .when_some(target_idx, |this, idx| {
            this.on_click(move |_, _, cx| {
                entity.update(cx, |s, cx| {
                    s.selected = Some(idx);
                    cx.notify();
                });
            })
        })
}

/// 状态点颜色（与 `card_view::status_color` 同源）：
/// 临时=朱砂 / 整理中=赭石 / 已连接=黛蓝 / 已归档=暖灰。
fn status_dot(status: CardStatus, theme: &Theme) -> Hsla {
    match status {
        CardStatus::Inbox => theme.danger,
        CardStatus::Organizing => theme.warning,
        CardStatus::Linked => theme.info,
        CardStatus::Archived => theme.muted_foreground,
    }
}

/// 类型图标选名（与 `card_view::kind_icon` 的映射一致）。
fn kind_icon_name(kind: &CardKind) -> IconName {
    match kind {
        CardKind::Fleeting => IconName::Sparkles,
        CardKind::Permanent => IconName::FilePen,
        CardKind::Structure => IconName::Layers,
        CardKind::Source => IconName::BookOpen,
        CardKind::Interface => IconName::List,
    }
}

/// 关系语义色：支持=黛蓝、反驳=朱砂（冲突即注意力）、延伸=靛蓝。
/// 与状态点色不冲突——这里编码的是「关系类型」，不是「卡片状态」。
fn relation_color(rel: RelationKind, theme: &Theme) -> Hsla {
    match rel {
        RelationKind::Support => theme.info,
        RelationKind::Refute => theme.danger,
        RelationKind::Extend => theme.link,
    }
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
                        .child("从左侧选择一张卡片"),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("或按 ⌥ Space 快速收集，把新材料放进来"),
                ),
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

// ---- 拖拽意图分派（组合动作，乐高式）----
//
// 拖卡 → 卡释放后，右栏顶部弹出「组合动作」面板：先选意图，再走对应分支。
// 三种意图 = 三个算子：Connect（建立关系）/ Aggregate（组成结构）/
// Reference（加入文章）。系统给建议，用户做决定——拖放只是手势。

/// 组合动作面板入口：按 `pending` 状态分派到三个分支。
///
/// 各分支均返回具体 `Div`（`IntoElement` 非 dyn 兼容，match 臂必须同型）。
fn render_action_panel(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    match state.pending.as_ref() {
        Some(PendingAction::Intent {
            source_idx,
            target_idx,
        }) => render_intent_chooser(*source_idx, *target_idx, state, state_entity, cx),
        Some(PendingAction::Link {
            source_idx,
            target_idx,
            rel,
        }) => render_link_builder(*source_idx, *target_idx, *rel, state, state_entity, cx),
        Some(PendingAction::Group {
            source_idx,
            target_idx,
            target,
        }) => render_group_panel(*source_idx, *target_idx, *target, state, state_entity, cx),
        Some(PendingAction::Cite { source_idx, target }) => {
            render_cite_panel(*source_idx, *target, state, state_entity, cx)
        }
        None => v_flex()
            .p_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().muted)
            .child(div().text_sm().child("（无待确认动作）")),
    }
}

/// 意图三选一：建立关系 / 组成结构 / 加入文章。
fn render_intent_chooser(
    source_idx: usize,
    target_idx: usize,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let source_title = state
        .cards
        .get(source_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let target_title = state
        .cards
        .get(target_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();

    v_flex()
        .gap_3()
        .p_4()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("组合动作"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{} → {}", source_title, target_title)),
        )
        .child(intent_row(
            "intent-connect",
            IconName::Link,
            "建立连接",
            "两卡保持独立，写一条有语义、有理由的边",
            theme,
            state_entity,
            PendingAction::Link {
                source_idx,
                target_idx,
                rel: RelationKind::Extend,
            },
        ))
        .child(intent_row(
            "intent-group",
            IconName::Layers,
            "组成结构",
            "把两张卡加入同一个主题集合（工作区）",
            theme,
            state_entity,
            PendingAction::Group {
                source_idx,
                target_idx,
                target: None,
            },
        ))
        .child(intent_row(
            "intent-cite",
            IconName::BookOpen,
            "加入文章",
            "让文章引用这张卡——引用，不复制",
            theme,
            state_entity,
            PendingAction::Cite {
                source_idx,
                target: None,
            },
        ))
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("系统给建议，用户做决定。"),
        )
        .child(
            Button::new("cancel-intent")
                .ghost()
                .label("取消")
                .on_click({
                    let entity = state_entity.clone();
                    move |_, window, cx| {
                        entity.update(cx, |state, cx| {
                            state.cancel_action(window, cx);
                            cx.notify();
                        });
                    }
                }),
        )
}

/// 意图三选一的单行：图标 + 标题 + 一句描述，整行可点。
fn intent_row(
    id: &'static str,
    icon: IconName,
    title: &'static str,
    desc: &'static str,
    theme: &Theme,
    entity: &gpui::Entity<AppState>,
    action: PendingAction,
) -> Stateful<Div> {
    let entity = entity.clone();
    div()
        .id(id)
        .w_full()
        .p_3()
        .rounded(px(6.))
        .border_1()
        .border_color(theme.border)
        .cursor(gpui::CursorStyle::PointingHand)
        .hover(|this| this.bg(theme.background))
        .on_click(move |_, _, cx| {
            entity.update(cx, |state, cx| {
                state.choose_intent(action.clone());
                cx.notify();
            });
        })
        .child(
            h_flex()
                .items_center()
                .gap_3()
                .child(
                    Icon::new(icon)
                        .size_5()
                        .text_color(theme.foreground),
                )
                .child(
                    v_flex()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(desc),
                        ),
                ),
        )
}

/// Connect 分支：关系选择器（源 → 目标、语义三选一、「为什么连接」）。
fn render_link_builder(
    source_idx: usize,
    target_idx: usize,
    rel: RelationKind,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let source_title = state
        .cards
        .get(source_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let target_title = state
        .cards
        .get(target_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();

    let entity_rel = state_entity.clone();
    let entity_confirm = state_entity.clone();
    let entity_cancel = state_entity.clone();

    v_flex()
        .gap_3()
        .p_4()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("建立连接"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{} → {}", source_title, target_title)),
        )
        .child(
            h_flex()
                .gap_2()
                .child(relation_button(
                    "支持",
                    RelationKind::Support,
                    rel,
                    &entity_rel,
                ))
                .child(relation_button(
                    "反驳",
                    RelationKind::Refute,
                    rel,
                    &entity_rel,
                ))
                .child(relation_button(
                    "延伸",
                    RelationKind::Extend,
                    rel,
                    &entity_rel,
                )),
        )
        .child(
            Input::new(&state.link_why_state)
                .id("link-why")
                .w_full(),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("confirm-link")
                        .primary()
                        .flex_1()
                        .label("连接")
                        .on_click(move |_, window, cx| {
                            entity_confirm.update(cx, |state, cx| {
                                state.confirm_link(window, cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("cancel-link")
                        .ghost()
                        .label("取消")
                        .on_click(move |_, window, cx| {
                            entity_cancel.update(cx, |state, cx| {
                                state.cancel_action(window, cx);
                                cx.notify();
                            });
                        }),
                ),
        )
}

/// Aggregate 分支：把源 + 目标加入同一工作区（选已有，或新建）。
fn render_group_panel(
    source_idx: usize,
    target_idx: usize,
    target: Option<usize>,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let source_title = state
        .cards
        .get(source_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let target_title = state
        .cards
        .get(target_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let workspaces: Vec<(usize, String, usize)> = state
        .assemblies
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == AssemblyKind::Workspace)
        .map(|(i, a)| (i, a.name.clone(), a.len()))
        .collect();

    let entity_confirm = state_entity.clone();
    let entity_cancel = state_entity.clone();

    v_flex()
        .gap_3()
        .p_4()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("组成结构"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{} + {} → 同一组合", source_title, target_title)),
        )
        .child(if workspaces.is_empty() {
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("（还没有工作区——直接在下面新建）")
        } else {
            v_flex()
                .gap_2()
                .children(workspaces.iter().map(|(i, name, count)| {
                    assembly_pick_row(
                        format!("asm-pick-{}", i),
                        name,
                        *count,
                        target == Some(*i),
                        theme,
                        {
                            let entity = state_entity.clone();
                            let i = *i;
                            move |_, _, cx| {
                                entity.update(cx, |state, cx| {
                                    let next = if state_group_target(&state.pending) == Some(i) {
                                        None
                                    } else {
                                        Some(i)
                                    };
                                    state.set_group_target(next);
                                    cx.notify();
                                });
                            }
                        },
                    )
                }))
        })
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("或新建工作区："),
        )
        .child(
            Input::new(&state.assembly_name_state)
                .id("assembly-name")
                .w_full(),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("confirm-group")
                        .primary()
                        .flex_1()
                        .label(if target.is_some() { "加入组合" } else { "新建并加入" })
                        .on_click(move |_, window, cx| {
                            entity_confirm.update(cx, |state, cx| {
                                state.confirm_group(window, cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("cancel-group")
                        .ghost()
                        .label("取消")
                        .on_click(move |_, window, cx| {
                            entity_cancel.update(cx, |state, cx| {
                                state.cancel_action(window, cx);
                                cx.notify();
                            });
                        }),
                ),
        )
}

/// Reference 分支：让文章引用源卡（选已有文章，或新建）。
fn render_cite_panel(
    source_idx: usize,
    target: Option<usize>,
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let source_title = state
        .cards
        .get(source_idx)
        .map(|c| c.title.clone())
        .unwrap_or_default();
    let articles: Vec<(usize, String, usize)> = state
        .assemblies
        .iter()
        .enumerate()
        .filter(|(_, a)| a.kind == AssemblyKind::Article)
        .map(|(i, a)| (i, a.name.clone(), a.len()))
        .collect();

    let entity_confirm = state_entity.clone();
    let entity_cancel = state_entity.clone();

    v_flex()
        .gap_3()
        .p_4()
        .border_b_1()
        .border_color(theme.border)
        .bg(theme.muted)
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .child("加入文章"),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{} 被文章引用（不复制）", source_title)),
        )
        .child(if articles.is_empty() {
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("（还没有文章——直接在下面新建）")
        } else {
            v_flex()
                .gap_2()
                .children(articles.iter().map(|(i, name, count)| {
                    assembly_pick_row(
                        format!("asm-pick-{}", i),
                        name,
                        *count,
                        target == Some(*i),
                        theme,
                        {
                            let entity = state_entity.clone();
                            let i = *i;
                            move |_, _, cx| {
                                entity.update(cx, |state, cx| {
                                    let next = if state_cite_target(&state.pending) == Some(i) {
                                        None
                                    } else {
                                        Some(i)
                                    };
                                    state.set_cite_target(next);
                                    cx.notify();
                                });
                            }
                        },
                    )
                }))
        })
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child("或新建文章："),
        )
        .child(
            Input::new(&state.assembly_name_state)
                .id("assembly-name-cite")
                .w_full(),
        )
        .child(
            h_flex()
                .gap_2()
                .child(
                    Button::new("confirm-cite")
                        .primary()
                        .flex_1()
                        .label(if target.is_some() { "引用进文章" } else { "新建并引用" })
                        .on_click(move |_, window, cx| {
                            entity_confirm.update(cx, |state, cx| {
                                state.confirm_cite(window, cx);
                                cx.notify();
                            });
                        }),
                )
                .child(
                    Button::new("cancel-cite")
                        .ghost()
                        .label("取消")
                        .on_click(move |_, window, cx| {
                            entity_cancel.update(cx, |state, cx| {
                                state.cancel_action(window, cx);
                                cx.notify();
                            });
                        }),
                ),
        )
}

/// 组合选择行：已有工作区 / 文章的一项，可点选（再点取消）。
fn assembly_pick_row(
    id: String,
    name: &str,
    count: usize,
    selected: bool,
    theme: &Theme,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(if selected { theme.foreground } else { theme.border })
        .when(selected, |this| this.bg(theme.background))
        .cursor(gpui::CursorStyle::PointingHand)
        .on_click(on_click)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_sm().truncate().child(name.to_string()))
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .flex_shrink_0()
                        .child(format!("{} 张", count)),
                ),
        )
}

/// Group 分支当前选中的组合下标（无则 `None`）。
fn state_group_target(pending: &Option<PendingAction>) -> Option<usize> {
    match pending {
        Some(PendingAction::Group { target, .. }) => *target,
        _ => None,
    }
}

/// Cite 分支当前选中的文章下标（无则 `None`）。
fn state_cite_target(pending: &Option<PendingAction>) -> Option<usize> {
    match pending {
        Some(PendingAction::Cite { target, .. }) => *target,
        _ => None,
    }
}

fn relation_button(
    label: &'static str,
    kind: RelationKind,
    current: RelationKind,
    entity: &gpui::Entity<AppState>,
) -> Button {
    let entity = entity.clone();
    Button::new(format!("rel-{:?}", kind))
        .when(current == kind, |this| this.primary())
        .when(current != kind, |this| this.ghost())
        .label(label)
        .on_click(move |_, _, cx| {
            entity.update(cx, |state, cx| {
                state.set_pending_relation(kind);
                cx.notify();
            });
        })
}

/// 右侧栏：出处与关联面板。
fn render_source_panel(
    state: &AppState,
    state_entity: &gpui::Entity<AppState>,
    cx: &App,
) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let selected = state.selected.and_then(|i| state.cards.get(i));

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
                    .child("选中卡片后，这里显示来源与关联。"),
            ),
        Some(m) => {
            let card = m.clone();
            let ink = cinnabar(theme);
            // 选中内容：挑出 Quote 块作为摘录（朱砂引线）。
            let excerpt = card
                .blocks
                .iter()
                .find(|b| b.kind == BlockKind::Quote)
                .map(|b| b.content.clone());
            panel
                .when(state.pending.is_some(), |this| {
                    this.child(render_action_panel(state, state_entity, cx))
                })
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
                                                            Icon::new(source_icon_name(
                                                                card.provenance.source_kind,
                                                            ))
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
                                                                .child(source_display(&card)),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .child(format!(
                                                                    "{} · {}",
                                                                    card.provenance.source_kind.label(),
                                                                    card.created.format("%Y-%m-%d %H:%M")
                                                                )),
                                                        ),
                                                ),
                                        )
                                        .when_some(card.provenance.url.clone(), |this, url| {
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
                                .when_some(excerpt, |this, excerpt| {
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
                                                .when(card.tags.is_empty(), |this| {
                                                    this.child(
                                                        div()
                                                            .text_sm()
                                                            .text_color(theme.muted_foreground)
                                                            .child("（暂无标签）"),
                                                    )
                                                })
                                                .children(card.tags.iter().map(|t| {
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
                                // ── 相关卡片：真实关系边（目标 + 语义 + 理由）
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(panel_label("相关卡片", cx))
                                        .when(card.links.is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme.muted_foreground)
                                                    .child("（尚未关联）"),
                                            )
                                        })
                                        .children(card.links.iter().map(|l| {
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
                                                                .child(format!(
                                                                    "{} → {}",
                                                                    l.rel.label(),
                                                                    short_id(&l.to)
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(theme.muted_foreground)
                                                                .flex_shrink_0()
                                                                .child("连接"),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .child(l.why.clone().unwrap_or_default()),
                                                )
                                        }))
                                        .when(card.links.len() > 3, |this| {
                                            this.child(
                                                div()
                                                    .text_xs()
                                                    .text_color(theme.link)
                                                    .child(format!(
                                                        "查看更多 {} 条",
                                                        card.links.len() - 3
                                                    )),
                                            )
                                        }),
                                )
                                // ── 所在组合：本卡被哪些 Assembly 引用（只引用，不拥有）
                                .child(
                                    v_flex()
                                        .gap_2()
                                        .child(panel_label("所在组合", cx))
                                        .when(state.assemblies_containing(&card.id).is_empty(), |this| {
                                            this.child(
                                                div()
                                                    .text_sm()
                                                    .text_color(theme.muted_foreground)
                                                    .child("（尚未加入任何组合）"),
                                            )
                                        })
                                        .children(state.assemblies_containing(&card.id).iter().map(|i| {
                                            let asm = &state.assemblies[*i];
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    Icon::new(if asm.kind == AssemblyKind::Workspace {
                                                        IconName::Layers
                                                    } else {
                                                        IconName::BookOpen
                                                    })
                                                    .size_5()
                                                    .text_color(theme.muted_foreground),
                                                )
                                                .child(
                                                    div()
                                                        .text_sm()
                                                        .truncate()
                                                        .child(asm.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_xs()
                                                        .text_color(theme.muted_foreground)
                                                        .flex_shrink_0()
                                                        .child(format!("{} 张", asm.len())),
                                                )
                                        })),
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
                            if card.links.is_empty() {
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
fn panel_label(text: &str, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    div()
        .text_xs()
        .text_color(theme.muted_foreground)
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.to_string())
}

/// 来源显示名：优先原标题，否则退回来源类型。
fn source_display(card: &Card) -> String {
    card.provenance
        .title
        .clone()
        .unwrap_or_else(|| card.provenance.source_kind.label().to_string())
}

/// 来源方式 → 图标（与 `CardView` 的 provenance 渲染同源）。
fn source_icon_name(sk: SourceKind) -> IconName {
    match sk {
        SourceKind::Manual => IconName::FilePen,
        SourceKind::WebClip => IconName::Globe,
        SourceKind::VoiceTranscript => IconName::Mic,
        SourceKind::ImageOcr => IconName::Scan,
        SourceKind::PdfAnnotation => IconName::BookOpen,
    }
}

/// 卡片唯一坐标的短形式（取尾部 4 位，列表与卡片共用）。
fn short_id(id: &NoteId) -> String {
    let s = id.to_string();
    let tail = &s[s.len().saturating_sub(4)..];
    format!("#{}", tail)
}

/// 朱砂：主题里映射在 danger 位——只用于待处理提醒、引线与链接。
fn cinnabar(theme: &gpui_kit::component::theme::Theme) -> Hsla {
    theme.danger
}

/// 底部状态栏（gpui-kit `StatusBar`）。
fn render_status_bar(state: &AppState, cx: &App) -> impl gpui::IntoElement {
    let theme = cx.theme();
    let filter_label = match state.filter {
        None => "全部",
        Some(s) => s.label(),
    };
    let selected_title = state
        .selected
        .and_then(|i| state.cards.get(i))
        .map(|c| c.title.clone())
        .unwrap_or_else(|| "未选择素材".to_string());
    let pending = state.count_for(Some(CardStatus::Inbox));

    StatusBar::new()
        .left(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!(
                    "共 {} 条 · 待处理 {}",
                    state.cards.len(),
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

            let inbox_dir = PathBuf::from("data/inbox");
            let assemblies_path = PathBuf::from("data/assemblies.json");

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
                |window, cx| {
                    let state =
                        cx.new(|cx| AppState::new(window, cx, &inbox_dir, &assemblies_path));
                    cx.new(|cx| RootView::new(state.clone(), cx))
                },
            )
            .expect("failed to open EmptyNotes window");
        });
}
