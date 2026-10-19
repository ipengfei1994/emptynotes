pub mod luhmann;

use serde::{Deserialize, Serialize};
use std::fmt;

/// 卡片唯一坐标：时间戳（早期数据与种子卡）与卢曼编号（新卡，Folgezettel 分支制）两种形态。
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub enum NoteId {
    Timestamp(String),
    Luhmann(String),
}

impl fmt::Display for NoteId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NoteId::Timestamp(id) => write!(f, "{}", id),
            NoteId::Luhmann(id) => write!(f, "{}", id),
        }
    }
}
