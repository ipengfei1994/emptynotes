use crate::id::NoteId;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Link {
    pub from: NoteId,
    pub to: NoteId,
    pub description: Option<String>,
}
