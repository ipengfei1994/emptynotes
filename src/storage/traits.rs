use crate::error::AppError;
use crate::models::zettel::Zettel;
use crate::models::reference::Reference;

pub trait ZettelStorage {
    fn save_zettel(&self, zettel: &Zettel) -> Result<(), AppError>;
    fn load_zettel(&self, id: &str) -> Result<Zettel, AppError>;
}

pub trait ReferenceStorage {
    fn save_reference(&self, reference: &Reference) -> Result<(), AppError>;
    fn load_reference(&self, url: &str) -> Result<Reference, AppError>;
}