pub mod luhmann;
pub mod timestamp;
pub mod uuid;

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum NoteId {
    Timestamp(String),
    Uuid(String),
    Luhmann(String),
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoteId::Timestamp(id) => write!(f, "{}", id),
            NoteId::Uuid(id) => write!(f, "{}", id),
            NoteId::Luhmann(id) => write!(f, "{}", id),
        }
    }
}
