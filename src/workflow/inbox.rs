use crate::error::AppError;
use crate::id::NoteId;
use crate::models::material::{MaterialState, SourceKind};
use crate::models::zettel::Zettel;
use crate::storage::json::inbox::JsonInbox;
use crate::storage::traits::ZettelStorage;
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

    pub fn create_zettel(&self, id: NoteId, title: String, content: String) -> Result<Zettel, AppError> {
        let zettel = Zettel {
            id,
            title,
            content,
            created_at: Utc::now(),
            updated_at: Utc::now(),
            links: Vec::new(),
            source_kind: SourceKind::Manual,
            source_title: None,
            source_url: None,
            excerpt: None,
            tags: Vec::new(),
            state: MaterialState::Inbox,
        };
        self.storage.save_zettel(&zettel)?;
        Ok(zettel)
    }

    pub fn load_zettel(&self, id: &str) -> Result<Zettel, AppError> {
        self.storage.load_zettel(id)
    }

    pub fn save_zettel(&self, zettel: &Zettel) -> Result<(), AppError> {
        self.storage.save_zettel(zettel)
    }

    /// List every zettel currently sitting in the inbox, newest first.
    /// Used by the desktop GUI to render the capture queue.
    pub fn list(&self) -> Result<Vec<Zettel>, AppError> {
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
            match self.storage.load_zettel(&path.file_stem().unwrap().to_string_lossy()) {
                Ok(z) => items.push(z),
                Err(_) => continue,
            }
        }
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(items)
    }

    /// Delete a zettel file from the inbox. The inbox must be emptied by processing,
    /// so this is the other half of archiving.
    pub fn remove_zettel(&self, id: &str) -> Result<(), AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", id));
        fs::remove_file(file_path)?;
        Ok(())
    }

    /// Move a zettel from the inbox to the archive: load -> save -> remove.
    /// Archiving is a move, not a copy: the inbox is a queue that must drain.
    pub fn archive_to(&self, archive: &Archive, id: &str) -> Result<Zettel, AppError> {
        let zettel = self.load_zettel(id).map_err(|e| match e {
            AppError::Io(err) if err.kind() == io::ErrorKind::NotFound => AppError::Io(io::Error::new(
                io::ErrorKind::NotFound,
                format!("Note with ID {} not found in inbox", id),
            )),
            _ => e,
        })?;
        archive.archive_zettel(zettel.clone())?;
        self.remove_zettel(id)?;
        Ok(zettel)
    }
}

impl ZettelStorage for Inbox {
    fn save_zettel(&self, zettel: &Zettel) -> Result<(), AppError> {
        self.storage.save_zettel(zettel)
    }

    fn load_zettel(&self, id: &str) -> Result<Zettel, AppError> {
        self.storage.load_zettel(id)
    }
}
