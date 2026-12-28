use std::path::PathBuf;

use super::*;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("blockreader-notes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn backups(&self) -> PathBuf {
        self.0.join("backups")
    }

    fn open(&self) -> Notes {
        Notes::open(&self.0, &self.backups()).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn target(start: u32) -> Target {
    Target {
        block_hash: Some("aa".into()),
        height: Some(5),
        tx: Some(1),
        txid: Some("bb".into()),
        field: Some("push:out.0".into()),
        start: Some(start),
        len: Some(10),
        join_hash: None,
        on_finding: true,
    }
}

fn body(text: &str) -> Change {
    Change { body: Some(text.into()), ..Change::default() }
}

#[test]
fn second_editor_sees_the_newer_version() {
    let dir = Dir::new("conflict");
    let notes = dir.open();
    let first = notes.save(&target(0), body("one"), None).unwrap();
    notes.save(&target(0), body("two"), Some(first.version)).unwrap();
    match notes.save(&target(0), body("three"), Some(first.version)) {
        Err(NotesError::Conflict(newer)) => assert_eq!(newer.body, "two"),
        other => panic!("expected a conflict, got {other:?}"),
    }
    assert!(matches!(notes.save(&target(0), body("new"), None), Err(NotesError::Conflict(_))));
    let marked = notes.save(&target(0), Change { bookmarked: Some(true), ..Change::default() }, None).unwrap();
    assert_eq!((marked.body.as_str(), marked.bookmarked), ("two", true));
}

#[test]
fn shifted_ranges_reach_the_same_entry() {
    let dir = Dir::new("overlap");
    let notes = dir.open();
    let first = notes.save(&target(0), body("one"), None).unwrap();
    let again = notes.save(&target(4), Change { bookmarked: Some(true), ..Change::default() }, None).unwrap();
    assert_eq!(first.id, again.id);
    let other = notes.save(&target(20), body("other"), None).unwrap();
    assert_ne!(first.id, other.id);
}

#[test]
fn every_change_can_be_undone_in_order() {
    let dir = Dir::new("undo");
    let notes = dir.open();
    let first = notes.save(&target(0), body("one"), None).unwrap();
    let second = notes.save(&target(0), body("two"), Some(first.version)).unwrap();
    notes.delete(second.id, second.version).unwrap();
    assert!(notes.get(first.id).unwrap().is_none());

    let history = notes.history(None, 10).unwrap();
    assert_eq!(history.iter().map(|h| h.action.as_str()).collect::<Vec<_>>(), ["Deleted", "Edited Note", "Added Note"]);
    assert!(matches!(notes.undo(history[1].id), Err(NotesError::CannotUndo(_))));
    assert_eq!(notes.undo(history[0].id).unwrap().body, "two");
    assert!(matches!(notes.undo(history[0].id), Err(NotesError::CannotUndo(_))));

    let undo_of_undo = notes.history(None, 1).unwrap()[0].id;
    assert!(notes.undo(undo_of_undo).unwrap().deleted);
}

#[test]
fn undoing_the_first_change_removes_the_entry() {
    let dir = Dir::new("undo-first");
    let notes = dir.open();
    notes.save(&target(0), body("one"), None).unwrap();
    let id = notes.history(None, 1).unwrap()[0].id;
    assert!(notes.undo(id).unwrap().deleted);
    assert!(notes.list(Show::All, None, 10).unwrap().is_empty());
    let fresh = notes.save(&target(0), Change { bookmarked: Some(true), ..Change::default() }, None).unwrap();
    assert_eq!(fresh.body, "");
}

#[test]
fn long_notes_are_refused() {
    let dir = Dir::new("long");
    let notes = dir.open();
    assert!(notes.save(&target(0), body(&"é".repeat(MAX_BODY)), None).is_ok());
    assert!(matches!(notes.save(&target(20), body(&"a".repeat(MAX_BODY + 1)), None), Err(NotesError::TooLong)));
}

#[test]
fn backups_restore_after_the_data_is_gone() {
    let dir = Dir::new("restore");
    let notes = dir.open();
    notes.save(&target(0), body("keep me"), None).unwrap();
    let backup = notes.back_up_daily().unwrap().unwrap();
    assert!(notes.back_up_daily().unwrap().is_none());
    drop(notes);

    let new_data = dir.0.join("new");
    assert!(restore(&backup, &new_data, &dir.backups()).unwrap().is_none());
    let notes = Notes::open(&new_data, &dir.backups()).unwrap();
    let kept = notes.list(Show::Notes, None, 10).unwrap();
    assert_eq!(kept[0].body, "keep me");
    notes.save(&target(0), body("newer"), Some(kept[0].version)).unwrap();
    drop(notes);

    let saved = restore(&backup, &new_data, &dir.backups()).unwrap().unwrap();
    let old = Connection::open(saved).unwrap();
    assert_eq!(old.query_row("SELECT body FROM entries", [], |r| r.get::<_, String>(0)).unwrap(), "newer");
    let notes = Notes::open(&new_data, &dir.backups()).unwrap();
    assert_eq!(notes.list(Show::Notes, None, 10).unwrap()[0].body, "keep me");
}

#[test]
fn only_real_backups_are_restored() {
    let dir = Dir::new("bad-restore");
    let fake = dir.0.join("fake.db");
    std::fs::write(&fake, "not a database").unwrap();
    assert!(restore(&fake, &dir.0, &dir.backups()).is_err());
    assert!(restore(&dir.0.join("missing.db"), &dir.0, &dir.backups()).is_err());
}

#[test]
fn old_backups_are_removed() {
    let dir = Dir::new("rotate");
    std::fs::create_dir_all(dir.backups()).unwrap();
    for n in 1..=20 {
        std::fs::write(dir.backups().join(format!("notes-2020-01-{n:02}.db")), "").unwrap();
    }
    std::fs::write(dir.backups().join("notes-before-v2-1.db"), "").unwrap();
    dir.open().back_up_daily().unwrap();
    let left = list_backups(&dir.backups());
    assert_eq!(left.len(), 14);
    assert!(left[0].ends_with("notes-2020-01-08.db"));
    assert!(dir.backups().join("notes-before-v2-1.db").exists());
}

#[test]
fn upgrades_back_up_first_and_keep_notes() {
    let dir = Dir::new("upgrade");
    dir.open().save(&target(0), body("old"), None).unwrap();
    let steps = [MIGRATIONS, &["ALTER TABLE entries ADD COLUMN color TEXT"]].concat();
    let notes = Notes::open_with(&dir.0, &dir.backups(), &steps).unwrap();
    assert_eq!(notes.list(Show::Notes, None, 10).unwrap()[0].body, "old");
    assert_eq!(std::fs::read_dir(dir.backups()).unwrap().count(), 1);
    drop(notes);
    assert!(matches!(Notes::open(&dir.0, &dir.backups()), Err(NotesError::Newer)));
}
