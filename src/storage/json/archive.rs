use crate::card::Card;
use crate::error::AppError;
use crate::storage::traits::CardStorage;
use std::fs::File;
use std::path::Path;

pub struct JsonArchive {
    path: String,
}

impl JsonArchive {
    pub fn new(path: &str) -> Self {
        JsonArchive {
            path: path.to_string(),
        }
    }
}

impl CardStorage for JsonArchive {
    fn save_card(&self, card: &Card) -> Result<(), AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", card.id));
        let file = File::create(file_path)?;
        serde_json::to_writer_pretty(file, card)?;
        Ok(())
    }

    fn load_card(&self, id: &str) -> Result<Card, AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", id));
        let file = File::open(file_path)?;
        let card = serde_json::from_reader(file)?;
        Ok(card)
    }
}
