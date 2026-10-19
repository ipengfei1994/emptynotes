use serde::{Deserialize, Serialize};

/// 来源方式（PRD §3.1 解剖标记 #8：来源 = provenance）。
///
/// 上提并取代旧 `models::material::SourceKind`——迁移第二步（PRD §7）将其从旧模型
/// 收敛为卡片公共 domain 类型，使 `Card` 成为全仓库唯一根模型、彻底解除对 `models`
/// 的依赖（旧模块已删除）。
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceKind {
    /// 手记：无外部出处的手写笔记。
    #[default]
    Manual,
    /// 网页剪藏。
    WebClip,
    /// 语音转写 / 口述。
    VoiceTranscript,
    /// 图片识别（OCR）。
    ImageOcr,
    /// PDF 标注。
    PdfAnnotation,
    /// 任意界面选中即捕（全局热键 ⌥⇧C 的成果，F3 捕捉层）。
    Selection,
}

impl SourceKind {
    /// 中文标签（UI 出处面板 / 列表行副行使用）。
    pub fn label(&self) -> &'static str {
        match self {
            SourceKind::Manual => "手记",
            SourceKind::WebClip => "网页剪藏",
            SourceKind::VoiceTranscript => "语音转写",
            SourceKind::ImageOcr => "图片识别",
            SourceKind::PdfAnnotation => "PDF标注",
            SourceKind::Selection => "选中即捕",
        }
    }
}
