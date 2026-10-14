use crate::error::AppError;
use crate::models::zettel::Zettel;
use crate::storage::traits::ZettelStorage;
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

impl ZettelStorage for JsonArchive {
    fn save_zettel(&self, zettel: &Zettel) -> Result<(), AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", zettel.id));
        let file = File::create(file_path)?;
        serde_json::to_writer_pretty(file, zettel)?;
        Ok(())
    }

    fn load_zettel(&self, id: &str) -> Result<Zettel, AppError> {
        let file_path = Path::new(&self.path).join(format!("{}.json", id));
        let file = File::open(file_path)?;
        let zettel = serde_json::from_reader(file)?;
        Ok(zettel)
    }
}