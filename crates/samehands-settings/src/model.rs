//! The user's `samehands.toml` as the app works on it. Nothing is written before the first change;
//! an edit that would break the file, or that is based on an old copy of it, is not written at all.

use samehands_config::builtin::starter;
use samehands_config::edit::{self, Op};
use samehands_config::shortcuts::{Library, library};
use samehands_core::Os;
#[cfg(not(windows))]
use samehands_host::configio::read_plain as read;
use samehands_host::configio::{ConfigRoot, ReadError};
// What the engine would not read, the window must not show either.
#[cfg(windows)]
use samehands_win::configio::read_hardened as read;
use std::path::PathBuf;
use std::time::SystemTime;

/// Why nothing was saved, in words for the user.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SaveError {
    /// The file cannot be read, or the engine ignores it as a whole.
    Broken(String),
    /// Somebody else changed the file in the meantime; the app shows the new state now.
    ChangedOutside,
    /// The result would have an error.
    Refused(String),
    Io(String),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::Broken(m) => write!(f, "Not saved: your settings file has an error ({m})."),
            SaveError::ChangedOutside => f.write_str(
                "Not saved: the settings file was just changed by another program. Please try again.",
            ),
            SaveError::Refused(m) => write!(f, "Not saved: {m}."),
            SaveError::Io(m) => write!(f, "Not saved: {m}."),
        }
    }
}

type Stamp = Option<(SystemTime, u64)>;

pub struct Model {
    /// The system all of this is for.
    os: Os,
    root: ConfigRoot,
    text: String,
    /// `None` = there is no file yet and `text` is the starter.
    stamp: Stamp,
    broken: Option<String>,
    lib: Library,
    undo: Vec<String>,
    backed_up: bool,
    revision: u64,
}

impl Model {
    pub fn open(root: ConfigRoot, os: Os) -> Model {
        let mut m = Model {
            os,
            root,
            text: String::new(),
            stamp: None,
            broken: None,
            lib: library("", os),
            undo: Vec::new(),
            backed_up: false,
            revision: 0,
        };
        m.load();
        m
    }

    pub fn path(&self) -> PathBuf {
        self.root.main_file()
    }

    pub fn root(&self) -> &ConfigRoot {
        &self.root
    }

    pub fn lib(&self) -> &Library {
        &self.lib
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Changes whenever `lib` does.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Why the file cannot be edited, if so.
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// A file of rules for this PC alone lies over the one the app edits.
    pub fn overlay(&self) -> Option<PathBuf> {
        let name = self.root.overlay.as_ref()?;
        Some(self.root.path.join("machines").join(format!("{name}.toml"))).filter(|p| p.exists())
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Pick up a change made outside the app. Returns whether there was one.
    pub fn refresh(&mut self) -> bool {
        if self.stamp_now() == self.stamp {
            return false;
        }
        let before = (self.text.clone(), self.broken.clone());
        self.load();
        let changed = (&before.0, &before.1) != (&self.text, &self.broken);
        if changed {
            self.undo.clear();
        }
        changed
    }

    pub fn apply(&mut self, ops: &[Op]) -> Result<(), SaveError> {
        let new = self.checked(ops)?;
        if new == self.text {
            // Saying "saved" would be a lie: something else in the file decides.
            return Err(SaveError::Refused("another line of your settings file decides this".into()));
        }
        let old = std::mem::replace(&mut self.text, new);
        if let Err(e) = self.write() {
            self.text = old;
            return Err(e);
        }
        self.undo.push(old);
        self.show();
        Ok(())
    }

    /// Take back the last change of this session.
    pub fn undo(&mut self) -> Result<(), SaveError> {
        self.up_to_date()?;
        let Some(old) = self.undo.pop() else { return Ok(()) };
        let new = std::mem::replace(&mut self.text, old);
        if let Err(e) = self.write() {
            self.undo.push(std::mem::replace(&mut self.text, new));
            return Err(e);
        }
        self.show();
        Ok(())
    }

    fn checked(&mut self, ops: &[Op]) -> Result<String, SaveError> {
        self.up_to_date()?;
        if let Some(b) = &self.broken {
            return Err(SaveError::Broken(b.clone()));
        }
        let new = edit::apply(&self.text, ops, self.os).map_err(|e| SaveError::Refused(e.to_string()))?;
        let known = |m: &str| self.lib.problems.iter().any(|p| p.message == m);
        match library(&new, self.os).problems.iter().find(|p| p.is_error() && !known(&p.message)) {
            Some(p) => Err(SaveError::Refused(p.message.trim_end_matches('.').to_string())),
            None => Ok(new),
        }
    }

    fn up_to_date(&mut self) -> Result<(), SaveError> {
        if self.refresh() { Err(SaveError::ChangedOutside) } else { Ok(()) }
    }

    fn stamp_now(&self) -> Stamp {
        let m = std::fs::metadata(self.path()).ok()?;
        Some((m.modified().ok()?, m.len()))
    }

    fn load(&mut self) {
        // Before the text: a write in between is then noticed by the next refresh.
        self.stamp = self.stamp_now();
        match read(&self.path()) {
            Ok(t) => {
                self.broken = edit::apply(&t, &[], self.os).err().map(|e| e.to_string());
                self.text = t;
            }
            Err(ReadError::Missing) => (self.text, self.broken) = (starter(self.os).to_string(), None),
            Err(ReadError::Refused(m) | ReadError::Io(m)) => {
                (self.text, self.broken) = (String::new(), Some(m));
            }
        }
        self.show();
    }

    fn show(&mut self) {
        self.lib = library(&self.text, self.os);
        if self.broken.is_none() {
            self.broken = self.lib.rejected.clone();
        }
        self.revision += 1;
    }

    fn write(&mut self) -> Result<(), SaveError> {
        let path = self.path();
        let io = |what: &str, e: std::io::Error| SaveError::Io(format!("{what} {}: {e}", path.display()));
        std::fs::create_dir_all(&self.root.path).map_err(|e| io("cannot create the folder of", e))?;
        // A link stays a link: what it leads to is written.
        let real = if path.is_symlink() { std::fs::canonicalize(&path).ok() } else { None };
        let real = real.as_deref().unwrap_or(&path);
        // The new file takes the place of the old one, which not every system refuses then.
        if std::fs::metadata(real).is_ok_and(|m| m.permissions().readonly()) {
            return Err(io("cannot write", std::io::ErrorKind::PermissionDenied.into()));
        }
        if !self.backed_up && path.exists() {
            // Not a file copy: that would copy "read-only" too, and the next backup would fail.
            std::fs::read(&path)
                .and_then(|old| std::fs::write(path.with_extension("toml.bak"), old))
                .map_err(|e| io("cannot back up", e))?;
        }
        // Whole or not at all: the engine may read at any moment.
        let tmp = real.with_extension("toml.new");
        std::fs::write(&tmp, &self.text).and_then(|_| std::fs::rename(&tmp, real)).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            io("cannot write", e)
        })?;
        self.backed_up = true;
        self.stamp = self.stamp_now();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use samehands_config::edit::NewValue;
    use samehands_config::model::Scope;
    use samehands_core::{Convention, Trigger};

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn open(name: &str, text: Option<&str>) -> (Dir, Model) {
        let path = std::env::temp_dir().join(format!("samehands-model-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        if let Some(t) = text {
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("samehands.toml"), t).unwrap();
        }
        let root = ConfigRoot { path: path.clone(), chosen_by: "test", overlay: None };
        (Dir(path), Model::open(root, Os::Windows))
    }

    fn block(chord: &str) -> Op {
        let trigger = Trigger::parse(chord, Convention::Mac).unwrap().0;
        Op::Set { scope: Scope::Global, trigger, value: NewValue::Block }
    }

    fn on_disk(m: &Model) -> String {
        std::fs::read_to_string(m.path()).unwrap()
    }

    #[test]
    fn opening_writes_nothing_and_the_first_change_writes_the_starter_with_it() {
        let (dir, mut m) = open("fresh", None);
        assert!(!dir.0.exists());
        m.apply(&[block("cmd+t")]).unwrap();
        assert!(on_disk(&m).starts_with("# Same Hands settings") && on_disk(&m).contains("\"cmd+t\""));
        assert!(!dir.0.join("samehands.toml.bak").exists(), "there was nothing to back up");
        m.undo().unwrap();
        assert_eq!(on_disk(&m), starter(Os::Windows));
        assert!(!m.can_undo());
    }

    #[test]
    fn the_file_as_it_was_is_kept_once() {
        let mine = "# mine\nversion = 1\n";
        let (dir, mut m) = open("backup", Some(mine));
        m.apply(&[block("cmd+t")]).unwrap();
        m.apply(&[block("cmd+r")]).unwrap();
        assert_eq!(std::fs::read_to_string(dir.0.join("samehands.toml.bak")).unwrap(), mine);
        assert!(on_disk(&m).starts_with("# mine\n"));
        assert!(!dir.0.join("samehands.toml.new").exists());
    }

    #[test]
    fn a_change_from_outside_is_shown_and_never_overwritten() {
        let (_dir, mut m) = open("outside", Some("version = 1\n"));
        let theirs = "version = 1\n[bind]\n\"cmd+k\" = \"block\"\n";
        std::fs::write(m.path(), theirs).unwrap();
        let before = m.revision();
        assert_eq!(m.apply(&[block("cmd+t")]), Err(SaveError::ChangedOutside));
        assert_eq!(on_disk(&m), theirs);
        assert!(m.revision() > before && m.text() == theirs);
        m.apply(&[block("cmd+t")]).unwrap();
        assert!(on_disk(&m).contains("cmd+k") && on_disk(&m).contains("cmd+t"));
        assert!(!m.refresh(), "its own write is not a change from outside");
    }

    #[test]
    fn a_broken_file_is_never_written() {
        let bad = "version = 1\n[bind\n";
        let (_dir, mut m) = open("broken", Some(bad));
        assert!(m.broken().is_some_and(|b| b.contains("line 2")), "{:?}", m.broken());
        assert!(m.lib().rows.len() > 100, "the shipped shortcuts are still listed");
        assert!(matches!(m.apply(&[block("cmd+t")]), Err(SaveError::Broken(_))));
        assert_eq!(on_disk(&m), bad);
        // Fixed in an editor: the app notices.
        std::fs::write(m.path(), "version = 1\n").unwrap();
        assert!(m.refresh() && m.broken().is_none());
    }

    #[test]
    fn a_file_the_engine_ignores_counts_as_broken() {
        for text in
            ["[bind]\n\"cmd+j\" = \"edit.copy\"\n", "version = 2\n", "version = 1\nrequires = \">=99\"\n"]
        {
            let (_dir, mut m) = open("ignored", Some(text));
            assert!(m.broken().is_some(), "{text}");
            assert!(matches!(m.apply(&[block("cmd+t")]), Err(SaveError::Broken(_))));
            assert_eq!(on_disk(&m), text);
        }
    }

    #[test]
    fn an_edit_without_effect_is_not_called_saved() {
        let (_dir, mut m) = open("same", Some("version = 1\n[bind]\n\"cmd+t\" = \"block\"\n"));
        assert!(matches!(m.apply(&[block("cmd+t")]), Err(SaveError::Refused(_))));
    }

    #[test]
    #[allow(clippy::permissions_set_readonly_false)]
    fn a_read_only_file_is_refused_and_can_be_saved_once_it_is_not() {
        let (dir, mut m) = open("readonly", Some("version = 1\n"));
        let read_only = |on: bool| {
            let mut p = std::fs::metadata(dir.0.join("samehands.toml")).unwrap().permissions();
            p.set_readonly(on);
            std::fs::set_permissions(dir.0.join("samehands.toml"), p).unwrap();
        };
        read_only(true);
        assert!(matches!(m.apply(&[block("cmd+t")]), Err(SaveError::Io(_))));
        assert_eq!(on_disk(&m), "version = 1\n");
        assert!(!dir.0.join("samehands.toml.new").exists());
        read_only(false);
        m.apply(&[block("cmd+t")]).unwrap();
        let mut later =
            Model::open(ConfigRoot { path: dir.0.clone(), chosen_by: "test", overlay: None }, Os::Windows);
        later.apply(&[block("cmd+r")]).unwrap();
    }

    /// People who keep their settings in one folder for all computers put links in the places of the files.
    #[cfg(unix)]
    #[test]
    fn a_link_to_the_file_stays_a_link() {
        let (dir, mut m) = open("link", Some("version = 1\n"));
        let (link, real) = (dir.0.join("samehands.toml"), dir.0.join("elsewhere.toml"));
        std::fs::rename(&link, &real).unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        m.apply(&[block("cmd+t")]).unwrap();
        assert!(link.symlink_metadata().unwrap().is_symlink());
        assert!(std::fs::read_to_string(&real).unwrap().contains("cmd+t"));
    }

    #[test]
    fn an_edit_with_an_error_is_refused() {
        let (_dir, mut m) = open("refused", Some("version = 1\n"));
        // Windows locks the PC on Win+L before any program sees it.
        assert!(matches!(m.apply(&[block("win+l")]), Err(SaveError::Refused(_))));
        assert_eq!((on_disk(&m).as_str(), m.can_undo()), ("version = 1\n", false));
    }
}
