use emptynotes::card::{Card, CardKind, Provenance};
use emptynotes::id::NoteId;
use emptynotes::storage::json::cards::{load_cards, save_cards};
use tempfile::tempdir;

fn now() -> chrono::DateTime<chrono::Utc> {
    chrono::DateTime::parse_from_rfc3339("2026-10-19T10:00:00Z")
        .unwrap()
        .with_timezone(&chrono::Utc)
}

#[test]
fn cards_survive_save_and_load_roundtrip() {
    let dir = tempdir().expect("temp dir");
    let path = dir.path().join("cards.json");
    let card = Card::new(
        NoteId::Luhmann("21/3a1".into()),
        CardKind::Permanent,
        "论提问的质量",
        Provenance::manual(now()),
        now(),
    );
    save_cards(&path, std::slice::from_ref(&card)).expect("save");
    let loaded = load_cards(&path);
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].title, "论提问的质量");
    assert_eq!(loaded[0].id, card.id);
}

#[test]
fn missing_cards_file_loads_empty() {
    let dir = tempdir().expect("temp dir");
    assert!(load_cards(&dir.path().join("nope.json")).is_empty());
}
