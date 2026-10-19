use emptynotes::error::AppError;
use emptynotes::id::NoteId;
use emptynotes::workflow::archive::Archive;
use emptynotes::workflow::export;
use emptynotes::workflow::inbox::Inbox;
use std::fs;
use tempfile::tempdir;

#[test]
fn test_archive_card() -> Result<(), AppError> {
    let temp_dir = tempdir()?;
    let inbox_dir = temp_dir.path().join("inbox");
    let archive_dir = temp_dir.path().join("archive");
    let inbox_path = inbox_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;
    let archive_path = archive_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;

    let inbox = Inbox::new(inbox_path);
    let archive = Archive::new(archive_path);

    let id = "20250425120000".to_string();
    let card = inbox.create_card(
        NoteId::Timestamp(id.clone()),
        "Test Note".to_string(),
        "Test content.".to_string(),
    )?;

    archive.archive_card(card.clone())?;

    let archived = archive.load_card(&id)?;
    assert_eq!(archived.id, card.id);
    assert_eq!(archived.title, "Test Note");
    assert_eq!(archived.blocks.len(), 1);
    Ok(())
}

#[test]
fn test_archive_moves_out_of_inbox() -> Result<(), AppError> {
    let temp_dir = tempdir()?;
    let inbox_dir = temp_dir.path().join("inbox");
    let archive_dir = temp_dir.path().join("archive");
    let inbox_path = inbox_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;
    let archive_path = archive_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;

    let inbox = Inbox::new(inbox_path);
    let archive = Archive::new(archive_path);

    let id = "20250425120000".to_string();
    inbox.create_card(
        NoteId::Timestamp(id.clone()),
        "Test Note".to_string(),
        "Test content.".to_string(),
    )?;

    inbox.archive_to(&archive, &id)?;

    assert!(!inbox_dir.join(format!("{}.json", id)).exists(), "inbox must be drained");
    assert!(archive_dir.join(format!("{}.json", id)).exists(), "archive must hold the card");
    let loaded = archive.load_card(&id)?;
    assert_eq!(loaded.title, "Test Note");
    Ok(())
}

#[test]
fn test_export_card() -> Result<(), AppError> {
    let temp_dir = tempdir()?;
    let inbox_dir = temp_dir.path().join("inbox");
    let export_dir = temp_dir.path().join("export");
    let archive_dir = temp_dir.path().join("archive");
    let inbox_path = inbox_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;
    let export_path = export_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;
    let archive_path = archive_dir
        .to_str()
        .ok_or_else(|| AppError::Io(std::io::Error::new(std::io::ErrorKind::Other, "Invalid path")))?;

    let inbox = Inbox::new(inbox_path);

    let id = "20250425120000".to_string();
    inbox.create_card(
        NoteId::Timestamp(id.clone()),
        "Test Note".to_string(),
        "Test content.".to_string(),
    )?;

    let export_file_path = export_dir.join(format!("{}.md", id));
    let result = export::export_card(&id, inbox_path, archive_path, export_path)?;
    assert!(result.contains(&format!("{}", export_file_path.display())));

    let exported_content = fs::read_to_string(&export_file_path)?;
    assert!(exported_content.contains("# Test Note"));
    assert!(exported_content.contains("**ID:** 20250425120000"));
    assert!(exported_content.contains("Test content."));
    Ok(())
}

#[test]
fn test_workflow_placeholder() {
    assert!(true);
}
