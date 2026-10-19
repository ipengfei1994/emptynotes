use tempfile::tempdir;
use emptynotes::error::AppError;
use emptynotes::id::NoteId;
use emptynotes::workflow::inbox::Inbox;

#[test]
fn test_create_card() -> Result<(), AppError> {
    let temp_dir = tempdir()?;
    let inbox_dir = temp_dir.path().join("inbox");
    let inbox_path = inbox_dir.to_str().ok_or_else(|| {
        AppError::Io(std::io::Error::new(
            std::io::ErrorKind::Other,
            "Invalid path",
        ))
    })?;
    let inbox = Inbox::new(inbox_path);
    let card = inbox.create_card(
        NoteId::Timestamp("20250425120000".to_string()),
        "Test Note".to_string(),
        "Test content.".to_string(),
    )?;
    assert_eq!(card.title, "Test Note");
    assert_eq!(card.blocks.len(), 1);
    Ok(())
}

#[test]
fn test_load_card() -> Result<(), AppError> {
    let temp_dir = tempdir()?;
    let inbox_dir = temp_dir.path().join("inbox");
    let inbox_path = inbox_dir.to_str().ok_or_else(|| {
        AppError::Io(std::io::Error::new(
            std::io::ErrorKind::Other,
            "Invalid path",
        ))
    })?;
    let inbox = Inbox::new(inbox_path);

    let id = "20250425120000".to_string();
    let card = inbox.create_card(
        NoteId::Timestamp(id.clone()),
        "Test Note".to_string(),
        "Test content.".to_string(),
    )?;

    let loaded = inbox.load_card(&id)?;

    assert_eq!(loaded.id, card.id);
    assert_eq!(loaded.title, "Test Note");
    assert_eq!(loaded.blocks.len(), 1);
    Ok(())
}
