use crate::cli::parser::{CliArgs, Commands};
use crate::error::AppError;
use crate::id::NoteId;
use crate::utils::input::read_input;
use crate::workflow::archive::Archive;
use crate::workflow::export;
use crate::workflow::inbox::Inbox;
use std::fs;
use std::io;

pub fn run(args: CliArgs) -> Result<(), AppError> {
    match args.command {
        Commands::Create { id_type } => {
            let inbox = Inbox::new(&args.inbox_path);
            let title = read_input("Title: ");
            let title = if title.is_empty() {
                "Untitled".to_string()
            } else {
                title
            };
            let content = read_input("Content: ");
            let id = match id_type {
                crate::cli::parser::IdType::Timestamp => {
                    NoteId::Timestamp(crate::id::timestamp::generate_timestamp_id())
                }
                crate::cli::parser::IdType::Uuid => {
                    NoteId::Uuid(crate::id::uuid::generate_uuid_id())
                }
                crate::cli::parser::IdType::Luhmann => {
                    NoteId::Luhmann(crate::id::luhmann::generate_luhmann_id(None))
                }
            };
            let card = inbox.create_card(id, title, content)?;
            println!("Created card: {} [{}]", card.title, card.id);
            Ok(())
        }
        Commands::Archive { id } => {
            let inbox = Inbox::new(&args.inbox_path);
            let archive = Archive::new(&args.archive_path);
            inbox.archive_to(&archive, &id)?;
            println!("Archived card with ID: {}", id);
            Ok(())
        }
        Commands::Export { id } => {
            let exported =
                export::export_card(&id, &args.inbox_path, &args.archive_path, &args.export_path)?;
            println!("Exported card: {}", exported);
            Ok(())
        }
        Commands::List { source } => {
            let path = if source == "inbox" {
                &args.inbox_path
            } else if source == "archive" {
                &args.archive_path
            } else {
                return Err(AppError::Io(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Source must be 'inbox' or 'archive'",
                )));
            };

            println!("Listing cards in {}:", source);
            let entries = fs::read_dir(path)?;
            for entry in entries {
                let entry = entry?;
                if entry.path().extension().and_then(|s| s.to_str()) == Some("json") {
                    if let Some(file_name) = entry.file_name().to_str() {
                        let id = file_name.strip_suffix(".json").unwrap_or(file_name);
                        println!("- ID: {}", id);
                    }
                }
            }
            Ok(())
        }
    }
}
