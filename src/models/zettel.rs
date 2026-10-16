use crate::id::NoteId;
use crate::models::link::Link;
use crate::models::material::{MaterialState, SourceKind};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Zettel {
    pub id: NoteId,
    pub title: String,
    pub content: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub links: Vec<Link>,
    /// Where this material came from (web clip, voice transcript, image OCR, PDF annotation, or a manual note).
    #[serde(default)]
    pub source_kind: SourceKind,
    /// Title of the originating page / document, if any.
    #[serde(default)]
    pub source_title: Option<String>,
    /// URL or file path of the origin, if any.
    #[serde(default)]
    pub source_url: Option<String>,
    /// The exact passage the user selected when clipping — the provenance anchor.
    #[serde(default)]
    pub excerpt: Option<String>,
    /// Free-form tags (anti-categorization: structure emerges from tags + links, not folders).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Processing state in the capture→organize→connect→archive pipeline.
    #[serde(default)]
    pub state: MaterialState,
}
