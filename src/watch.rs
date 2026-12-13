use crate::err::{Err, Result};
use crate::theme::matugen_paths;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

// dropping this struct is the off switch. notify doesn't have a stop
// method i trust more than just letting the watcher go out of scope,
// so the field is intentionally named _watcher and the type is a handle.
pub struct WatchHandle {
    _watcher: RecommendedWatcher,
}

impl WatchHandle {
    pub fn start(root: &Path, tx: mpsc::Sender<PathBuf>) -> Result<Self> {
        let gi = build_gitignore(root);
        let root_buf = root.to_path_buf();
        // leading-edge debounce, 250ms. editors on save often emit a
        // little burst (write, chmod, rename) and one keystroke should
        // not respawn the target five times. starts 5s in the past so
        // the very first save after enabling watch isn't eaten.
        let mut last_fire = Instant::now() - Duration::from_secs(5);

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(ev) = res else {
                return;
            };
            // notify is chatty: opens, reads, closes, chmods. we only
            // care about things being created/modified/removed.
            match ev.kind {
                EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_) => {}
                _ => return,
            }
            // multi-path events basically don't happen for the single-file
            // edits we care about. first path wins, we move on.
            let Some(path) = ev.paths.first() else {
                return;
            };
            if is_ignored(path, &root_buf, &gi) {
                return;
            }
            let now = Instant::now();
            if now.duration_since(last_fire) < Duration::from_millis(250) {
                return;
            }
            last_fire = now;
            let _ = tx.send(path.clone());
        })
        .map_err(|e| Err::Watch(e.to_string()))?;

        watcher
            .watch(root, RecursiveMode::Recursive)
            .map_err(|e| Err::Watch(e.to_string()))?;

        Ok(Self { _watcher: watcher })
    }

    // watch the *directory*, not the file: matugen writes via temp-file
    // + rename, and a watch on the old inode goes deaf after the first
    // wallpaper change. non-recursive because colors.json sits right
    // there and we don't need to be in matugen's whole cache business.
    //
    // returns None when matugen hasn't produced a file yet. main just
    // lives with that; polling around waiting for it to appear felt
    // like more machinery than this feature earns.
    pub fn start_matugen(tx: mpsc::Sender<()>) -> Option<Self> {
        let target = matugen_paths().into_iter().find(|p| p.is_file())?;
        let dir = target.parent()?.to_path_buf();
        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            let Ok(ev) = res else {
                return;
            };
            if ev.paths.iter().any(|p| p.ends_with("colors.json")) {
                let _ = tx.send(());
            }
        })
        .ok()?;
        watcher.watch(&dir, RecursiveMode::NonRecursive).ok()?;
        Some(Self { _watcher: watcher })
    }
}

// only the root .gitignore, deliberately. walking every nested
// .gitignore in a big repo felt like overkill for "did a file change",
// and is_ignored() hardcodes the noisy offenders anyway.
fn build_gitignore(root: &Path) -> Gitignore {
    let mut builder = GitignoreBuilder::new(root);
    let gi_path = root.join(".gitignore");
    if gi_path.is_file() {
        let _ = builder.add(gi_path);
    }
    builder.build().unwrap_or_else(|_| Gitignore::empty())
}

// same offenders every watch tool ends up hardcoding: build output
// changes constantly and none of it means "rerun the target". skip
// these even if the user's .gitignore forgot to.
fn is_ignored(path: &Path, root: &Path, gi: &Gitignore) -> bool {
    for comp in path.components() {
        let s = comp.as_os_str().to_string_lossy();
        if matches!(
            s.as_ref(),
            ".git" | "target" | "node_modules" | "dist" | ".next"
        ) {
            return true;
        }
    }
    let rel = path.strip_prefix(root).unwrap_or(path);
    gi.matched_path_or_any_parents(rel, path.is_dir())
        .is_ignore()
}
