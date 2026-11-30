use crate::model::Sound;
use std::path::{Path, PathBuf};

pub const AUDIO_EXTS: &[&str] = &["mp3", "wav", "ogg", "flac"];

pub fn is_audio(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn make_sound(path: PathBuf) -> Sound {
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("sound")
        .to_string();
    Sound { id: uuid::Uuid::new_v4().to_string(), path, name, image: None, hotkey: None, gain_db: 0.0 }
}

/// Recursively collect audio files under `dir`, sorted by path.
pub fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else if is_audio(&p) {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Add `paths` to `sounds`, skipping ones already present. Returns how many were added.
pub fn add_paths(sounds: &mut Vec<Sound>, paths: Vec<PathBuf>) -> usize {
    let mut added = 0;
    for p in paths {
        if !is_audio(&p) || sounds.iter().any(|s| s.path == p) {
            continue;
        }
        sounds.push(make_sound(p));
        added += 1;
    }
    added
}

/// Sync `sounds` with the watched folders: add new audio files found there and drop sounds
/// whose file vanished from a watched folder. Sounds outside watched folders are untouched.
/// Returns (added, removed).
pub fn reconcile(sounds: &mut Vec<Sound>, watched: &[PathBuf]) -> (usize, usize) {
    let before = sounds.len();
    sounds.retain(|s| !(watched.iter().any(|d| s.path.starts_with(d)) && !s.path.exists()));
    let removed = before - sounds.len();
    let added = watched.iter().map(|d| add_paths(sounds, scan_folder(d))).sum();
    (added, removed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_and_dedupe() {
        let dir = std::env::temp_dir().join(format!("echopad-lib-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for f in ["a.mp3", "b.WAV", "notes.txt", "sub/c.ogg"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let found = scan_folder(&dir);
        assert_eq!(found.len(), 3);
        let mut sounds = vec![];
        assert_eq!(add_paths(&mut sounds, found.clone()), 3);
        assert_eq!(add_paths(&mut sounds, found), 0);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn reconcile_adds_and_removes_only_in_watched() {
        let root = std::env::temp_dir().join(format!("echopad-rec-{}", uuid::Uuid::new_v4()));
        let (watched, other) = (root.join("watched"), root.join("other"));
        std::fs::create_dir_all(&watched).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(watched.join("a.mp3"), b"x").unwrap();
        std::fs::write(other.join("keep.mp3"), b"x").unwrap();

        let mut sounds = vec![];
        add_paths(&mut sounds, vec![other.join("keep.mp3")]);
        assert_eq!(reconcile(&mut sounds, &[watched.clone()]), (1, 0));
        assert_eq!(sounds.len(), 2);

        // New file appears, watched file disappears, unwatched file also disappears.
        std::fs::write(watched.join("b.wav"), b"x").unwrap();
        std::fs::remove_file(watched.join("a.mp3")).unwrap();
        std::fs::remove_file(other.join("keep.mp3")).unwrap();
        assert_eq!(reconcile(&mut sounds, &[watched.clone()]), (1, 1));
        let names: Vec<_> = sounds.iter().map(|s| s.name.as_str()).collect();
        assert!(names.contains(&"b") && names.contains(&"keep") && !names.contains(&"a"));
        std::fs::remove_dir_all(root).ok();
    }
}
