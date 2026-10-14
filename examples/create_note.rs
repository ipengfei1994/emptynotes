use emptynotes::error::AppError;
use emptynotes::id::NoteId;
use emptynotes::workflow::inbox::Inbox;

fn main() -> Result<(), AppError> {
    let inbox = Inbox::new("data/inbox");
    let zettel = inbox.create_zettel(
        NoteId::Timestamp("20250424120000".to_string()),
        "Sample Note".to_string(),
        "This is a sample note content.".to_string(),
    )?;
    println!("Created zettel: {:?}", zettel);
    Ok(())
}
