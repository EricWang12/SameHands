//! The user's settings files: where they are, reading and compiling them, and the last good copy of a
//! file that is rejected as a whole (design §5.5, config-spec §11.3).

use samehands_config::parse::Parser;
use samehands_config::{
    AdvisoryFacts, CompileOutput, Diag, FileKind, HostFacts, Severity, SourceFile, compile, with_builtins,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Larger than any settings file.
pub const MAX_SIZE: u64 = 1024 * 1024;

/// The folder of the user's files, and how it was chosen.
#[derive(Clone, Debug)]
pub struct ConfigRoot {
    pub path: PathBuf,
    pub chosen_by: &'static str,
    pub overlay: Option<String>,
}

impl ConfigRoot {
    /// First match wins: `--config <dir>` > `SAMEHANDS_CONFIG_DIR` > `config_root` in the file about this
    /// computer (`local`) > `default`.
    pub fn choose(explicit: Option<PathBuf>, local: &Path, default: PathBuf) -> ConfigRoot {
        let local = LocalMachine::read(local);
        let overlay = local.as_ref().and_then(|l| l.overlay.clone());
        // Other programs run in another folder, so the path must not depend on this one.
        let full = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
        if let Some(p) = explicit {
            return ConfigRoot { path: full(p), chosen_by: "--config", overlay };
        }
        if let Some(p) = std::env::var_os("SAMEHANDS_CONFIG_DIR") {
            return ConfigRoot { path: full(p.into()), chosen_by: "SAMEHANDS_CONFIG_DIR", overlay };
        }
        if let Some(p) = local.and_then(|l| l.config_root) {
            return ConfigRoot { path: full(p.into()), chosen_by: "machine.toml config_root", overlay };
        }
        ConfigRoot { path: default, chosen_by: "default", overlay }
    }

    /// The file the settings app edits.
    pub fn main_file(&self) -> PathBuf {
        self.path.join("samehands.toml")
    }
}

/// `machine.toml`: what is true for this computer alone (never synced).
pub struct LocalMachine {
    pub overlay: Option<String>,
    pub config_root: Option<String>,
}

impl LocalMachine {
    pub fn read(file: &Path) -> Option<LocalMachine> {
        let text = std::fs::read_to_string(file).ok()?;
        let src = SourceFile::new("machine.toml", FileKind::Local, text.clone());
        let mut diags = Vec::new();
        let mut ord = 0;
        let m = Parser::new(0, &src, &mut diags, &mut ord).parse(&text);
        Some(LocalMachine { overlay: m.overlay, config_root: m.config_root })
    }
}

/// One user-layer file the daemon reads.
#[derive(Clone, Debug)]
pub struct ConfigFile {
    pub path: PathBuf,
    pub name: String,
    pub kind: FileKind,
}

pub fn files(root: &ConfigRoot) -> Vec<ConfigFile> {
    let mut v =
        vec![ConfigFile { path: root.main_file(), name: "samehands.toml".into(), kind: FileKind::User }];
    if let Some(o) = &root.overlay {
        v.push(ConfigFile {
            path: root.path.join("machines").join(format!("{o}.toml")),
            name: format!("machines/{o}.toml"),
            kind: FileKind::Machine,
        });
    }
    v
}

/// Write the starter `samehands.toml` if there is none. Returns its path and whether it was written.
/// For callers with the user's own rights only: the user's files stay the user's.
pub fn ensure_starter(root: &ConfigRoot, starter: &str) -> Result<(PathBuf, bool), String> {
    let p = root.main_file();
    if p.exists() {
        return Ok((p, false));
    }
    std::fs::create_dir_all(&root.path)
        .and_then(|_| std::fs::write(&p, starter))
        .map_err(|e| format!("cannot write {}: {e}", p.display()))?;
    Ok((p, true))
}

#[derive(Debug)]
pub enum ReadError {
    Missing,
    Refused(String),
    Io(String),
}

/// How a program reads one of the user's files.
pub type Read = fn(&Path) -> Result<String, ReadError>;

/// The text of a file, for a program with no more rights than the user. (Windows' engine has more, and a
/// reader of its own: `samehands_win::configio::read_hardened`.)
pub fn read_plain(path: &Path) -> Result<String, ReadError> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ReadError::Missing),
        Err(e) => return Err(ReadError::Io(e.to_string())),
    };
    // Opening a pipe would wait for a writer.
    if !meta.is_file() {
        return Err(ReadError::Refused("it is not a file".into()));
    }
    if meta.len() > MAX_SIZE {
        return Err(ReadError::Refused("the file is larger than 1 MiB".into()));
    }
    read_text(path)
}

/// The bytes as text. Tries again while an editor that saves by replacing has the file.
pub fn read_text(path: &Path) -> Result<String, ReadError> {
    let mut last = String::new();
    for _ in 0..5 {
        match std::fs::read(path) {
            Ok(bytes) => {
                return String::from_utf8(bytes)
                    .map_err(|_| ReadError::Io("the file is not valid UTF-8".into()));
            }
            Err(e) => {
                last = e.to_string();
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
    Err(ReadError::Io(last))
}

/// A cheap change fingerprint (modified time + size of every candidate file, missing included).
pub fn fingerprint(files: &[ConfigFile]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for f in files {
        let (t, s) = std::fs::metadata(&f.path)
            .map(|m| {
                let t = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(1);
                (t, m.len())
            })
            .unwrap_or((0, 0));
        for b in t.to_le_bytes().iter().chain(s.to_le_bytes().iter()) {
            h ^= *b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Last-good copies of user files (config-spec §11.3).
#[derive(Default)]
pub struct LastGood {
    texts: HashMap<String, String>,
    dir: Option<PathBuf>,
}

impl LastGood {
    /// `dir`: keep them there too, for the next start.
    pub fn new(dir: Option<PathBuf>) -> LastGood {
        let mut lg = LastGood { texts: HashMap::new(), dir };
        if let Some(d) = &lg.dir
            && let Ok(rd) = std::fs::read_dir(d)
        {
            for e in rd.flatten() {
                if let (Some(name), Ok(text)) =
                    (e.file_name().to_str().map(|s| s.replace("__", "/")), std::fs::read_to_string(e.path()))
                {
                    lg.texts.insert(name, text);
                }
            }
        }
        lg
    }
    fn get(&self, name: &str) -> Option<&String> {
        self.texts.get(name)
    }
    fn store(&mut self, name: &str, text: &str) {
        if self.texts.get(name).map(|t| t.as_str()) == Some(text) {
            return;
        }
        self.texts.insert(name.to_string(), text.to_string());
        if let Some(d) = &self.dir {
            let _ = std::fs::create_dir_all(d);
            let _ = std::fs::write(d.join(name.replace('/', "__")), text);
        }
    }
}

pub struct Loaded {
    pub output: CompileOutput,
    /// Read problems (SH2008 and IO), shown with the compile diagnostics.
    pub read_diags: Vec<Diag>,
    pub used_last_good: Vec<String>,
}

impl Loaded {
    pub fn all_diags(&self) -> impl Iterator<Item = &Diag> {
        self.read_diags.iter().chain(self.output.diagnostics.iter())
    }
    pub fn error_count(&self) -> usize {
        self.all_diags().filter(|d| d.is_error()).count()
    }
    /// The first config error (not host state such as SH6013), for the tray tooltip.
    pub fn first_config_error(&self) -> Option<&Diag> {
        self.all_diags().find(|d| d.is_error() && !d.code.starts_with("SH6"))
    }
}

/// Read, compile, substitute last-good for rejected files, recompile.
pub fn load_and_compile(
    root: &ConfigRoot,
    read: Read,
    facts: &HostFacts,
    advisory: &AdvisoryFacts,
    generation: u32,
    explain: bool,
    last_good: Option<&mut LastGood>,
) -> Loaded {
    let mut read_diags = Vec::new();
    let mut user = Vec::new();
    // There, but not to be read: (how many were read before it, the file).
    let mut unread: Vec<(usize, String, FileKind)> = Vec::new();
    for f in files(root) {
        match read(&f.path) {
            Ok(text) => user.push(SourceFile::new(f.name.clone(), f.kind, text)),
            Err(ReadError::Missing) => {
                if f.kind == FileKind::Machine {
                    read_diags.push(
                        Diag::new(
                            "SH2002",
                            Severity::Info,
                            format!("machine overlay {} does not exist", f.path.display()),
                        )
                        .at(&f.name, (0, 0)),
                    );
                }
            }
            Err(ReadError::Refused(why)) => {
                read_diags.push(Diag::new("SH2008", Severity::Error, why).at(&f.name, (0, 0)));
                unread.push((user.len(), f.name.clone(), f.kind));
            }
            Err(ReadError::Io(why)) => {
                read_diags.push(
                    Diag::new("SH2008", Severity::Error, format!("cannot read: {why}")).at(&f.name, (0, 0)),
                );
                unread.push((user.len(), f.name.clone(), f.kind));
            }
        }
    }
    let first = compile(&with_builtins(user.clone()), facts, advisory, generation, explain);
    let builtin_count = samehands_config::builtin::FILES.len();
    let rejected_user: Vec<usize> =
        first.rejected.iter().filter(|i| **i >= builtin_count).map(|i| i - builtin_count).collect();
    let mut used_last_good = Vec::new();
    let Some(lg) = last_good else {
        return Loaded { output: first, read_diags, used_last_good };
    };
    for (i, s) in user.iter().enumerate() {
        if !rejected_user.contains(&i) {
            lg.store(&s.name, &s.text);
        }
    }
    if rejected_user.is_empty() && unread.is_empty() {
        return Loaded { output: first, read_diags, used_last_good };
    }
    // A rejected or unreadable file is replaced by its last-good copy, or left out (lower layers apply).
    let mut subst = Vec::new();
    for i in 0..=user.len() {
        for (_, name, kind) in unread.iter().filter(|(before, ..)| *before == i) {
            if let Some(text) = lg.get(name) {
                subst.push(SourceFile::new(name.clone(), *kind, text.clone()));
                used_last_good.push(name.clone());
            }
        }
        let Some(s) = user.get(i) else { break };
        if !rejected_user.contains(&i) {
            subst.push(s.clone());
        } else if let Some(text) = lg.get(&s.name) {
            subst.push(SourceFile::new(s.name.clone(), s.kind, text.clone()));
            used_last_good.push(s.name.clone());
        }
    }
    let mut second = compile(&with_builtins(subst), facts, advisory, generation, explain);
    // Keep the rejection diagnostics of the first pass; the rest come from the second.
    let mut diags: Vec<Diag> = first
        .diagnostics
        .iter()
        .filter(|d| matches!(d.code, "SH1001" | "SH2005" | "SH2006"))
        .cloned()
        .collect();
    diags.extend(second.diagnostics.iter().cloned());
    second.diagnostics = diags;
    second.rejected = first.rejected.clone();
    Loaded { output: second, read_diags, used_last_good }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn dir(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("samehands-host-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    #[test]
    fn only_real_files_of_a_sensible_size_are_read() {
        let d = dir("read");
        let file = d.0.join("samehands.toml");
        assert!(matches!(read_plain(&file), Err(ReadError::Missing)));
        std::fs::write(&file, "version = 1\n").unwrap();
        assert_eq!(read_plain(&file).unwrap(), "version = 1\n");
        assert!(matches!(read_plain(&d.0), Err(ReadError::Refused(_))), "a folder");
        std::fs::write(&file, vec![b' '; MAX_SIZE as usize + 1]).unwrap();
        assert!(matches!(read_plain(&file), Err(ReadError::Refused(_))), "too large");
        std::fs::write(&file, [0xff, 0xfe, 0x00]).unwrap();
        assert!(matches!(read_plain(&file), Err(ReadError::Io(_))), "not text");
    }

    #[test]
    fn the_folder_can_be_chosen_for_this_computer() {
        let d = dir("root");
        let local = d.0.join("machine.toml");
        let choose = |explicit: Option<&str>| {
            ConfigRoot::choose(explicit.map(PathBuf::from), &local, PathBuf::from("default"))
        };
        assert_eq!((choose(None).path, choose(None).chosen_by), ("default".into(), "default"));
        let elsewhere = d.0.join("synced");
        std::fs::write(
            &local,
            format!("version = 1\noverlay = \"desk\"\nconfig_root = '{}'\n", elsewhere.display()),
        )
        .unwrap();
        let r = choose(None);
        assert_eq!((r.path, r.overlay.as_deref()), (elsewhere, Some("desk")));
        assert_eq!(choose(Some("here")).chosen_by, "--config");
        assert!(choose(Some("here")).path.is_absolute());
    }

    #[test]
    fn a_file_with_an_error_is_replaced_by_its_last_good_copy() {
        let d = dir("good");
        let root = ConfigRoot { path: d.0.clone(), chosen_by: "test", overlay: None };
        let mut good = LastGood::new(Some(d.0.join("last-good")));
        let mut load = |text: &[u8]| {
            std::fs::write(root.main_file(), text).unwrap();
            let facts = HostFacts::on(samehands_core::Os::Linux);
            load_and_compile(&root, read_plain, &facts, &AdvisoryFacts::default(), 1, false, Some(&mut good))
        };
        let l = load(b"version = 1\n[bind]\n\"cmd+j\" = \"edit.copy\"\n");
        assert_eq!((l.error_count(), l.used_last_good.len()), (0, 0));
        // Not TOML, and not even text.
        for broken in [&b"version = 1\n[bind\n"[..], &b"version = 1\n# caf\xe9\n"[..]] {
            let l = load(broken);
            assert!(l.error_count() > 0 && l.first_config_error().is_some());
            assert_eq!(l.used_last_good, ["samehands.toml"]);
        }
        // The next start of the program knows it too.
        assert!(LastGood::new(Some(d.0.join("last-good"))).get("samehands.toml").is_some());
    }
}
