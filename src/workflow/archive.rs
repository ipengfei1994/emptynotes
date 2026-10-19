use crate::card::Card;
use crate::error::AppError;
use crate::storage::json::archive::JsonArchive;
use crate::storage::traits::CardStorage;
use std::fs;

pub struct Archive {
    storage: JsonArchive,
}

impl Archive {
    pub fn new(path: &str) -> Self {
        if !std::path::Path::new(path).exists() {
            fs::create_dir_all(path).expect("Failed to create archive directory");
        }
        Archive {
            storage: JsonArchive::new(path),
        }
    }

    pub fn archive_card(&self, card: Card) -> Result<(), AppError> {
        self.storage.save_card(&card)?;
        Ok(())
    }

    pub fn load_card(&self, id: &str) -> Result<Card, AppError> {
        self.storage.load_card(id)
    }
}

impl CardStorage for Archive {
    fn save_card(&self, card: &Card) -> Result<(), AppError> {
        self.storage.save_card(card)
    }

    fn load_card(&self, id: &str) -> Result<Card, AppError> {
        self.storage.load_card(id)
    }
}
