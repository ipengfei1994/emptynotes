use crate::card::{Block, Card, CardKind, CardStatus, Provenance};
use crate::error::AppError;
use crate::id::NoteId;
use crate::storage::json::inbox::JsonInbox;
use crate::storage::traits::CardStorage;
use crate::workflow::archive::Archive;
use chrono::Utc;
use std::fs;
use std::io;
use std::path::Path;

pub struct Inbox {
    path: String,
    storage: JsonInbox,
}

impl Inbox {
    pub fn new(path: &str) -> Self {
        if !Path::new(path).exists() {
            fs::create_dir_all(path).expect("Failed to create inbox directory");
        }
        Inbox {
            path: path.to_string(),
            storage: JsonInbox::new(path),
        }
    }

    /// 创建一张手记态临时卡（菩提晋升的第一步：Capture 算子的产物）。
    pub fn create_card(
        &self,
        id: NoteId,
        title: String,
        content: String,
    ) -> Result<Card, AppError> {
        let now = Utc::now();
        let mut card = Card::new(id, CardKind::Fleeting, title, Provenance::manual(now), now);
        card.status = CardStatus::Inbox;
        card.blocks.push(Block::text(content));
        self.storage.save_card(&card)?;
        Ok(card)
    }

    pub fn load_card(&self, id: &str) -> Result<Card, AppError> {
        self.storage.load_card(id)
    }

    pub fn save_card(&self, card: &Card) -> Result<(), AppError> {
        self.storage.save_card(card)
    }

    /// 列出收件箱中所有卡，按创建时间倒序（最新在前）。
    pub fn list(&self) -> Result<Vec<Card>, AppError> {
        let mut items = Vec::new();
        if !Path::new(&self.path).exists() {
            return Ok(items);
        }
        for entry in fs::read_dir(&self.path)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            match self
                .storage
                .load_card(&path.file_stem().unwrap().to_string_lossy())
            {
                Ok(c) => items.push(c),
                Err(_) => continue,
            }
        }
        items.sort_by(|a, b| b.created.cmp(&a.created));
        Ok(items)
    }

    /// 从收件箱删除一张卡的 JSON 文件（归档即「移走」，收件箱是必须被清空的队列）。
    pub fn remove_card(&self, id: &str) -> Result<(), AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", id));
        fs::remove_file(file_path)?;
        Ok(())
    }

    /// 把一张卡从收件箱移动到归档：load → save → remove（移动而非复制）。
    pub fn archive_to(&self, archive: &Archive, id: &str) -> Result<Card, AppError> {
        let card = self.load_card(id).map_err(|e| match e {
            AppError::Io(err) if err.kind() == io::ErrorKind::NotFound => AppError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Card with ID {} not found in inbox", id),
            )),
            _ => e,
        })?;
        archive.archive_card(card.clone())?;
        self.remove_card(id)?;
        Ok(card)
    }
}

impl CardStorage for Inbox {
    fn save_card(&self, card: &Card) -> Result<(), AppError> {
        self.storage.save_card(card)
    }

    fn load_card(&self, id: &str) -> Result<Card, AppError> {
        self.storage.load_card(id)
    }
}
