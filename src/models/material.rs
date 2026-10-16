//! Material metadata: where a capture came from and how far it has been processed.
//!
//! These two enums are the spine of the literature-management workspace. They
//! encode two Zettelkasten principles directly:
//!
//! * [`SourceKind`] — provenance. Every entry in the inbox is a *material* pulled
//!   from somewhere (a web page, a voice memo, a scanned image, a PDF, or a
//!   hand-written note). Keeping the origin explicit fights the "Collector's
//!   Fallacy": collecting is not understanding, and you cannot revisit a thought
//!   you cannot trace back to where it started.
//! * [`MaterialState`] — the processing pipeline. Materials enter as `Inbox`
//!   (collected, unprocessed) and move through `Organizing` (split into atomic
//!   notes, annotated), `Linked` (woven into the network with contextual
//!   connections), and finally `Archived` (folded into a structure note). The
//!   left rail filters by this state rather than by folder, because folders
//!   pre-categorize — and pre-categorization is exactly what the method warns
//!   against.

use serde::{Deserialize, Serialize};

/// How a piece of material entered the system.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SourceKind {
    /// A note typed by hand, no external origin.
    #[default]
    Manual,
    /// Clipped from a web page.
    WebClip,
    /// Transcribed from speech / a voice memo.
    VoiceTranscript,
    /// Text recognized from an image.
    ImageOcr,
    /// Annotated passage from a PDF.
    PdfAnnotation,
}

impl SourceKind {
    /// Chinese label shown in the UI badge.
    pub fn label(&self) -> &'static str {
        match self {
            SourceKind::Manual => "手记",
            SourceKind::WebClip => "网页剪藏",
            SourceKind::VoiceTranscript => "语音转写",
            SourceKind::ImageOcr => "图片识别",
            SourceKind::PdfAnnotation => "PDF标注",
        }
    }
}

/// Processing state of a material in the capture→organize→connect→archive flow.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MaterialState {
    /// Collected but not yet processed (the raw capture queue).
    #[default]
    Inbox,
    /// Being split into atomic notes and annotated.
    Organizing,
    /// Woven into the network with contextual links.
    Linked,
    /// Folded into a structure note; considered "done".
    Archived,
}

impl MaterialState {
    /// Chinese label shown in the left-rail filter.
    pub fn label(&self) -> &'static str {
        match self {
            MaterialState::Inbox => "临时",
            MaterialState::Organizing => "整理中",
            MaterialState::Linked => "已连接",
            MaterialState::Archived => "已归档",
        }
    }

    /// All states in display order, used to render the filter rail.
    pub fn all() -> &'static [MaterialState] {
        &[
            MaterialState::Inbox,
            MaterialState::Organizing,
            MaterialState::Linked,
            MaterialState::Archived,
        ]
    }
}
