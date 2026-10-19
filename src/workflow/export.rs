use crate::card::{BlockKind, Card};
use crate::error::AppError;
use crate::workflow::archive::Archive;
use crate::workflow::inbox::Inbox;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;

/// 把一张卡导出为 Markdown（先查收件箱，未命中再查归档）。
pub fn export_card(
    id: &str,
    inbox_path: &str,
    archive_path: &str,
    export_dir: &str,
) -> Result<String, AppError> {
    let inbox = Inbox::new(inbox_path);
    let card: Card = match inbox.load_card(id) {
        Ok(card) => card,
        Err(_) => Archive::new(archive_path).load_card(id)?,
    };

    if !Path::new(export_dir).exists() {
        fs::create_dir_all(export_dir)?;
    }

    let export_path = Path::new(export_dir).join(format!("{}.md", id));
    let mut file = File::create(&export_path)?;
    writeln!(file, "# {}", card.title)?;
    writeln!(file, "\n**ID:** {}", card.id)?;
    writeln!(file, "**Created At:** {}", card.created)?;
    writeln!(file, "**Updated At:** {}", card.updated)?;
    writeln!(file, "**Status:** {}", card.status.label())?;
    if !card.tags.is_empty() {
        writeln!(file, "**Tags:** {}", card.tags.join(", "))?;
    }
    writeln!(file, "\n## Content")?;
    for block in &card.blocks {
        match block.kind {
            BlockKind::Text => writeln!(file, "{}", block.content)?,
            BlockKind::Quote => writeln!(file, "> {}", block.content)?,
            BlockKind::Annotation => writeln!(file, "_注：{}_", block.content)?,
        }
    }

    Ok(format!("Exported to {}", export_path.display()))
}
