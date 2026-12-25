//! The device's checkpoint key and the checkpoints it keeps outside every package (§14.4,
//! §19.2, in the MVP's software form).
//!
//! A per-user ECDSA P-384 key (`device-key.p384`, mode 0600 in a 0700 folder) signs the chain
//! checkpoints omr-app writes at batch end, export and close (and every 1,000 events). The
//! latest checkpoint of each project is also kept in that folder (`checkpoints/<project
//! UUID>.json`), outside the package: a chain cut short or rewritten behind the app's back no
//! longer verifies on open (SYS-011), even when the checkpoints stored in the package were
//! removed with it. The folder is `OMR_KEY_DIR` when set, else the platform data folder
//! (`$XDG_DATA_HOME/omr` or `~/.local/share/omr`; `~/Library/Application Support/omr` on
//! macOS; `%APPDATA%\omr` on Windows): see [`key_dir_for`]. A test or a program that embeds
//! omr-app can give its process a folder of its own instead ([`set_key_dir`]).
//!
//! Deferred (§19.2): the OS key store or TPM, rotation, and certification of device keys by
//! the institution. A checkpoint signed on another device is checked for a consistent
//! signature and its head hash only.

use crate::AppError;
use crate::export::{io_at, io_words};
use omr_store::{
    ChainError, Checkpoint, CheckpointSigner, CheckpointVerifier, EcdsaP384Signer, TrustedKeys,
};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

/// File name of the device key (hex of the 48-byte secret scalar).
pub const DEVICE_KEY_FILE: &str = "device-key.p384";

/// What to do when the key folder cannot be used (R10).
const REMEDY_KEY_DIR: &str = "make the folder writable by this user only, or set OMR_KEY_DIR \
                              to a private local folder (not a sync or network folder)";

/// The systems whose per-user data folders differ (see [`key_dir_for`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// Windows: `%APPDATA%`.
    Windows,
    /// macOS: `~/Library/Application Support`.
    MacOs,
    /// Linux and every other system: `$XDG_DATA_HOME`, else `~/.local/share`.
    Linux,
}

impl Platform {
    /// The system this program was built for.
    pub const fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }

    /// The environment variable the data folder needs when `OMR_KEY_DIR` is not set (on Linux,
    /// when `XDG_DATA_HOME` is not set either): the one an error names when [`key_dir_for`]
    /// finds no folder.
    pub const fn data_var(self) -> &'static str {
        match self {
            Self::Windows => "APPDATA",
            Self::MacOs | Self::Linux => "HOME",
        }
    }
}

/// The key folder of this process, once [`set_key_dir`] gave one.
static KEY_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Makes `dir` the key folder of this whole process, in place of `OMR_KEY_DIR` and the user's
/// data folder: a hook for tests and for programs that embed omr-app. A test cannot set
/// `OMR_KEY_DIR` for its own process (changing a running program's environment is unsafe in
/// Rust 2024); without a folder of its own, every exam it grades would keep its checkpoint,
/// signed with the user's device key, in the user's key folder. Give it before the first exam
/// is graded or opened. It is given once: a later call changes nothing and returns its `dir` as
/// the error.
pub fn set_key_dir(dir: PathBuf) -> Result<(), PathBuf> {
    KEY_DIR.set(dir)
}

/// The folder holding the device key and the external checkpoints on this computer: the one
/// [`set_key_dir`] gave this process, else [`key_dir_for`]'s. This crate's own tests get a
/// temporary folder at first use.
pub fn key_dir() -> Option<PathBuf> {
    #[cfg(test)]
    KEY_DIR.get_or_init(tests::temporary_key_dir);
    KEY_DIR
        .get()
        .cloned()
        .or_else(|| key_dir_for(Platform::current(), |name| std::env::var_os(name)))
}

/// The folder holding the device key and the external checkpoints on `platform`, with `var`
/// reading the environment (an empty variable counts as unset): `OMR_KEY_DIR` when set, else
/// `omr` in the user's data folder: `%APPDATA%` on Windows; `$HOME/Library/Application
/// Support` on macOS, where `XDG_DATA_HOME` is ignored, as Mac apps ignore it; elsewhere
/// `$XDG_DATA_HOME`, else `$HOME/.local/share`. `None` when [`Platform::data_var`] is not set
/// either.
pub fn key_dir_for(platform: Platform, var: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("OMR_KEY_DIR") {
        return Some(d);
    }
    let data = match platform {
        Platform::Windows => var("APPDATA"),
        Platform::MacOs => var("HOME").map(|h| h.join("Library").join("Application Support")),
        Platform::Linux => {
            var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local").join("share")))
        }
    };
    data.map(|d| d.join("omr"))
}

fn dir_or_err() -> Result<PathBuf, AppError> {
    key_dir().ok_or_else(|| {
        AppError::Store(format!(
            "no folder for the device's checkpoint key ({} is not set): {REMEDY_KEY_DIR}",
            Platform::current().data_var()
        ))
    })
}

/// Creates `dir` (and its parents) private to this user.
pub fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir_all(dir)
    }
}

/// Writes `bytes` to a new private file (mode 0600 on Unix) at `path`; refuses an existing
/// file. A file that cannot be written whole (the disk fills) is removed again.
pub fn write_private_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    create_private(path, |f| f.write_all(bytes))
}

/// Creates the private file `path` (mode 0600 on Unix; an existing file is refused) and fills it
/// with `fill`, synced; removes it again when it cannot be filled whole.
fn create_private(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    let filled = fill(&mut f).and_then(|()| f.sync_all());
    if filled.is_err() {
        drop(f);
        let _ = std::fs::remove_file(path);
    }
    filled
}

/// The device's checkpoint signer, created on first use. Two processes creating it at once
/// agree on one key (the file is linked into place without replacing).
pub fn device_signer() -> Result<EcdsaP384Signer, AppError> {
    signer_in(&dir_or_err()?)
}

/// [`device_signer`], its key kept in the folder `dir`. A file error is said in words
/// ([`io_words`]), with what to do about a folder that cannot be made or written; a file that
/// stands where `dir`, or a folder it is in, goes is named instead, with what to do about it.
fn signer_in(dir: &Path) -> Result<EcdsaP384Signer, AppError> {
    let fail = |what: &str, e: &dyn std::fmt::Display| {
        AppError::Store(format!(
            "device checkpoint key in {}: {what}: {e}; {REMEDY_KEY_DIR}",
            dir.display()
        ))
    };
    let failed = |what: &str, e: &std::io::Error| match file_in_place(dir) {
        Some(file) => AppError::Store(format!(
            "device checkpoint key in {}: {}",
            dir.display(),
            file_in_place_words(&file)
        )),
        None => fail(what, &io_words(e)),
    };
    let path = dir.join(DEVICE_KEY_FILE);
    for _ in 0..50 {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let secret = hex::decode(text.trim()).map_err(|e| fail("unreadable key", &e))?;
                return EcdsaP384Signer::from_secret_bytes(&secret)
                    .map_err(|e| fail("unusable key", &e));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(failed("cannot read the key", &e)),
        }
        create_private_dir(dir).map_err(|e| failed("cannot create the folder", &e))?;
        // A fresh scalar (a random 48-byte value is a valid P-384 scalar with overwhelming
        // probability; an invalid one is drawn again).
        let secret = loop {
            let mut s = [0u8; 48];
            rand::fill(&mut s);
            if EcdsaP384Signer::from_secret_bytes(&s).is_ok() {
                break s;
            }
        };
        let tmp = dir.join(format!(
            "{DEVICE_KEY_FILE}.{}.tmp",
            uuid::Uuid::now_v7().simple()
        ));
        write_private_new(&tmp, hex::encode(secret).as_bytes())
            .map_err(|e| failed("cannot write the key", &e))?;
        let linked = std::fs::hard_link(&tmp, &path);
        let _ = std::fs::remove_file(&tmp);
        match linked {
            Ok(()) => {}
            // Another process created it first: use theirs.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(failed("cannot store the key", &e)),
        }
    }
    Err(AppError::Store(format!(
        "device checkpoint key in {}: could not be created; {REMEDY_KEY_DIR}",
        dir.display()
    )))
}

/// The file that stands where the folder `dir`, or a folder it is in, goes, if one does: the
/// folder cannot be made there, nor anything in it read.
fn file_in_place(dir: &Path) -> Option<PathBuf> {
    let dir: PathBuf = dir.components().collect();
    dir.ancestors()
        .find(|d| std::fs::metadata(d).is_ok_and(|m| !m.is_dir()))
        .map(Path::to_path_buf)
}

/// The file `file` that stands where a folder goes ([`file_in_place`]), in words: named, with
/// what to do about it.
fn file_in_place_words(file: &Path) -> String {
    format!(
        "{} is a file, not a folder; move or rename that file",
        file.display()
    )
}

/// The error of the folder `dir` that could not be made (`e`) to hold the file `file`, when a
/// file stands where `dir`, or a folder it is in, goes: that file, named after `file`, with what
/// to do about it, as an I/O error of `e`'s kind (exit code 8). `None` when no file stands there.
pub fn file_in_place_at(file: &Path, dir: &Path, e: &std::io::Error) -> Option<AppError> {
    file_in_place(dir).map(|found| {
        AppError::Io(std::io::Error::new(
            e.kind(),
            format!("{}: {}", file.display(), file_in_place_words(&found)),
        ))
    })
}

/// Verifies stored checkpoints: those of this device's key fully; those of another device's
/// key for a signature consistent with the key they carry (device certification is
/// deferred, §19.2).
pub struct DeviceVerifier {
    own: TrustedKeys,
    own_id: String,
}

impl DeviceVerifier {
    /// Trusts `signer`'s key.
    pub fn new(signer: &dyn CheckpointSigner) -> Result<Self, AppError> {
        let mut own = TrustedKeys::new();
        let own_id = own
            .trust_signer(signer)
            .map_err(|e| AppError::Internal(format!("device key: {e}")))?;
        Ok(Self { own, own_id })
    }
}

impl CheckpointVerifier for DeviceVerifier {
    fn verify(&self, cp: &Checkpoint) -> Result<(), ChainError> {
        if cp.key_id == self.own_id {
            return self.own.verify(cp);
        }
        let mut theirs = TrustedKeys::new();
        theirs
            .trust_sec1(&cp.public_key)
            .map_err(|_| ChainError::BadSignature { seq: cp.seq })?;
        theirs.verify(cp)
    }
}

fn checkpoint_path(dir: &Path, project: &str) -> Option<PathBuf> {
    // Project UUIDs only (no path separators can reach the file name).
    if project.is_empty() || !project.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    Some(dir.join("checkpoints").join(format!("{project}.json")))
}

/// The latest checkpoint this device holds for `project`, its signature verified (see
/// [`DeviceVerifier`]; a key replaced since keeps its checkpoints usable). `Ok(None)` when it
/// holds none; an error when the file was altered (SYS-011).
pub fn external_checkpoint(
    project: &str,
    verifier: &DeviceVerifier,
) -> Result<Option<Checkpoint>, AppError> {
    match key_dir() {
        Some(dir) => external_checkpoint_in(&dir, project, verifier),
        None => Ok(None),
    }
}

/// [`external_checkpoint`], kept in the key folder `dir`. A file that cannot be read is said as
/// [`unusable_checkpoint`] says it.
fn external_checkpoint_in(
    dir: &Path,
    project: &str,
    verifier: &DeviceVerifier,
) -> Result<Option<Checkpoint>, AppError> {
    let Some(path) = checkpoint_path(dir, project) else {
        return Ok(None);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(unusable_checkpoint("cannot read the checkpoint", &path, &e)),
    };
    let altered = |why: String| {
        AppError::Store(format!(
            "SYS-011 audit chain: this device's checkpoint of the project ({}) {why}; the \
             project is not opened. Report it to the exam's QA officer",
            path.display()
        ))
    };
    let cp: Checkpoint =
        serde_json::from_slice(&bytes).map_err(|e| altered(format!("is unreadable ({e})")))?;
    if cp.project != project {
        return Err(altered("names another project".into()));
    }
    verifier
        .verify(&cp)
        .map_err(|e| altered(format!("does not verify ({e})")))?;
    Ok(Some(cp))
}

/// Keeps `cp` as the device's latest checkpoint of its project (an older one never replaces
/// a newer one).
pub fn record_checkpoint(cp: &Checkpoint) -> Result<(), AppError> {
    match key_dir() {
        Some(dir) => record_checkpoint_in(&dir, cp),
        None => Ok(()),
    }
}

/// [`record_checkpoint`], in the key folder `dir`. A file error is said as
/// [`unusable_checkpoint`] says it.
fn record_checkpoint_in(dir: &Path, cp: &Checkpoint) -> Result<(), AppError> {
    let Some(path) = checkpoint_path(dir, &cp.project) else {
        return Ok(());
    };
    let fail = |e: &dyn std::fmt::Display| {
        AppError::Store(format!(
            "cannot keep the checkpoint in {}: {e}; {REMEDY_KEY_DIR}",
            path.display()
        ))
    };
    let failed = |e: &std::io::Error| unusable_checkpoint("cannot keep the checkpoint", &path, e);
    if let Ok(b) = std::fs::read(&path)
        && let Ok(old) = serde_json::from_slice::<Checkpoint>(&b)
        && old.seq > cp.seq
    {
        return Ok(());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    create_private_dir(dir).map_err(|e| failed(&e))?;
    let tmp = dir.join(format!(
        "{}.{}.tmp",
        cp.project,
        uuid::Uuid::now_v7().simple()
    ));
    let bytes = serde_json::to_vec(cp).map_err(|e| fail(&e))?;
    write_private_new(&tmp, &bytes).map_err(|e| failed(&e))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        failed(&e)
    })
}

/// The error of the checkpoint file `path`, in a key folder's `checkpoints` folder, that could
/// not be read or kept (`what`: "cannot keep the checkpoint"), in words: a file that stands where
/// that folder, or a folder it is in, goes is named, with what to do about it; any other file
/// error `e` is said in words ([`io_words`]), with what to do about a folder that cannot be made
/// or written.
fn unusable_checkpoint(what: &str, path: &Path, e: &std::io::Error) -> AppError {
    let lead = format!("{what} in {}", path.display());
    AppError::Store(match path.parent().and_then(file_in_place) {
        Some(file) => format!("{lead}: {}", file_in_place_words(&file)),
        None => format!("{lead}: {}; {REMEDY_KEY_DIR}", io_words(e)),
    })
}

fn registry_path(exam: &omr_model::ExamId) -> Option<PathBuf> {
    key_dir().map(|d| d.join("exams").join(format!("{exam}.json")))
}

/// The other project this device graded exam `exam` into, if that project still exists
/// (SEC-04): sheets printed for one exam must not be accepted by a second exam that reuses
/// their spec and key, e.g. another sitting.
pub fn exam_claimed_by(exam: &omr_model::ExamId, project_dir: &Path) -> Option<PathBuf> {
    let bytes = std::fs::read(registry_path(exam)?).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    let other = PathBuf::from(v["project"].as_str()?);
    let me = std::path::absolute(project_dir).ok()?;
    (other != me && other.join("project.omr").exists()).then_some(other)
}

/// Records `project_dir` as the project of exam `exam` on this device. A file error is said as a
/// checkpoint that cannot be kept is said ([`record_checkpoint`]), as an I/O error of the
/// system's kind (exit code 8): a file that stands where the folder of these records (`exams` in
/// the key folder), or a folder it is in, goes is named, after the record it was to hold, with
/// what to do about it ([`file_in_place_at`]); any other error names that folder (never the copy
/// of the record written first), or the record when it cannot be put in place, with what went
/// wrong in words ([`io_words`]) and what to do about a folder that cannot be made or written.
pub fn claim_exam(exam: &omr_model::ExamId, project_dir: &Path) -> Result<(), AppError> {
    let Some(path) = registry_path(exam) else {
        return Ok(());
    };
    let me = std::path::absolute(project_dir).map_err(|e| io_at(project_dir, e))?;
    let dir = path.parent().unwrap_or(Path::new("."));
    create_private_dir(dir)
        .map_err(|e| file_in_place_at(&path, dir, &e).unwrap_or_else(|| unclaimable(dir, &e)))?;
    let tmp = dir.join(format!("{exam}.{}.tmp", uuid::Uuid::now_v7().simple()));
    let body = serde_json::json!({"project": me.to_string_lossy()});
    write_private_new(&tmp, body.to_string().as_bytes()).map_err(|e| unclaimable(dir, &e))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        unclaimable(&path, &e)
    })
}

/// The file error `e` at `at`, the folder of the records of exams graded on this device or one of
/// these records ([`claim_exam`]), in words ([`io_words`]), with what to do about a folder that
/// cannot be made or written: still an I/O error of `e`'s kind.
fn unclaimable(at: &Path, e: &std::io::Error) -> AppError {
    AppError::Io(std::io::Error::new(
        e.kind(),
        format!("{}: {}; {REMEDY_KEY_DIR}", at.display(), io_words(e)),
    ))
}

/// Writes `bytes` to `path`, replacing it, as a file private to the user (mode 0600 on Unix,
/// also when it existed with a wider mode): exports, crops and reports hold Restricted data
/// (PDPL, §16.3). The file is written whole or not at all: the bytes go to a private copy beside
/// it (`<name>.tmp`), synced, which then takes its place in one step, so a write that stops (a
/// full disk, a crash) leaves the file as it was. A copy that a stopped write left is replaced by
/// the next write. On Windows a file that another program holds open without letting it be
/// deleted, as Excel holds a workbook, cannot be replaced: the error is the system's "being used
/// by another process".
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    write_private_with(path, |f| f.write_all(bytes))
}

/// [`write_private`], the file's new contents written by `fill`.
fn write_private_with(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    stage_with(path, fill)?;
    if let Err(e) = replaceable(path) {
        unstage(path);
        return Err(e);
    }
    replace_staged(path)?;
    sync_dir(
        path.parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    );
    Ok(())
}

/// The private copy of `path` that its new contents are written to first, beside it:
/// `<name>.tmp`.
pub(crate) fn staged_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

/// Writes `bytes` to the private copy of `path` ([`staged_path`]), synced, for
/// [`replace_staged`] to put in its place. A copy that a stopped write left is replaced; a copy
/// that cannot be written whole is removed again.
pub(crate) fn stage_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    stage_with(path, |f| f.write_all(bytes))
}

/// [`stage_private`], the copy's contents written by `fill`.
fn stage_with(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let copy = staged_path(path);
    let _ = std::fs::remove_file(&copy);
    create_private(&copy, fill)
}

/// Whether the file at `path` can be replaced now (where there is none, one can be put). On
/// Windows a file that another program holds open without letting it be deleted, as Excel holds
/// a workbook, cannot: the error is the system's "being used by another process", where
/// replacing the file would only say that access is denied.
#[cfg(windows)]
pub(crate) fn replaceable(path: &Path) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    /// The right to delete a file, which replacing it takes.
    const DELETE: u32 = 0x0001_0000;
    match std::fs::OpenOptions::new().access_mode(DELETE).open(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Whether the file at `path` can be replaced now: on this system a file is replaced even while
/// another program holds it open.
#[cfg(not(windows))]
pub(crate) fn replaceable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Puts the copy that [`stage_private`] wrote in the place of `path`, replacing the file there in
/// one step; the copy is removed when it cannot be.
pub(crate) fn replace_staged(path: &Path) -> std::io::Result<()> {
    let copy = staged_path(path);
    std::fs::rename(&copy, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&copy);
    })
}

/// Removes the copy of `path` that will not be put in its place.
pub(crate) fn unstage(path: &Path) {
    let _ = std::fs::remove_file(staged_path(path));
}

/// Flushes a folder's entries (a file put in its place) to disk; best effort, where a folder can
/// be opened.
pub(crate) fn sync_dir(dir: &Path) {
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
}

/// Prepares an export destination (§16.3, SYS-015): refused inside a sync folder or on a
/// network mount (Restricted data must stay on university devices), before anything is made
/// there; created private to the user when it does not exist yet (an existing folder keeps its
/// permissions).
pub fn export_dir(dir: &Path) -> Result<(), AppError> {
    omr_store::location::check_location(&place(dir)).map_err(crate::store::store_error)?;
    if !dir.exists() {
        create_private_dir(dir).map_err(|e| io_at(dir, e))?;
    }
    Ok(())
}

/// Where the folder `dir` is, or will be once made, as the location check sees a folder that is
/// there: an absolute path whose part that is there already is as [`std::fs::canonicalize`]
/// names it (links followed), so that a place is checked before anything is made in it. The part
/// not there yet is made as plain folders, so a `..` in it is the folder above (on Linux and
/// macOS an absolute path keeps its `..`).
fn place(dir: &Path) -> PathBuf {
    let abs = std::path::absolute(dir).unwrap_or_else(|_| dir.to_path_buf());
    for there in abs.ancestors() {
        if let (Ok(mut real), Ok(rest)) = (std::fs::canonicalize(there), abs.strip_prefix(there)) {
            for part in rest.components() {
                match part {
                    Component::ParentDir => {
                        real.pop();
                    }
                    Component::CurDir => {}
                    part => real.push(part),
                }
            }
            return real;
        }
    }
    abs
}

/// Runs `export`, which writes into the export destination `dir` ([`export_dir`], made first
/// when it is not there): when the export fails, the folders made for `dir` are taken away again
/// while empty, so that an export that wrote nothing leaves no folder behind. A folder that holds
/// anything stays, and so does one that was there before.
pub(crate) fn in_export_dir<T>(
    dir: &Path,
    export: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    // looked for where `dir` will be (`place`): a folder that was there before is never among
    // them, also when a `..` in `dir` leads back to it
    let missing: Vec<PathBuf> = place(dir)
        .ancestors()
        .take_while(|d| !d.as_os_str().is_empty() && d.symlink_metadata().is_err())
        .map(Path::to_path_buf)
        .collect();
    let result = export_dir(dir).and_then(|()| export());
    if result.is_err() {
        // Innermost first: a folder that holds anything stays, and so do the ones that hold it.
        for d in &missing {
            let _ = std::fs::remove_dir(d);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An environment that holds `vars` and nothing else.
    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |name: &str| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| OsString::from(v))
        }
    }

    /// A Mac keeps the key folder in Application Support, where Mac apps keep their data, and
    /// does not read XDG_DATA_HOME, as Mac apps do not.
    #[test]
    fn a_mac_keeps_the_key_folder_in_application_support() {
        let support = Some(PathBuf::from("/Users/a/Library/Application Support/omr"));
        let home = [("HOME", "/Users/a")];
        assert_eq!(key_dir_for(Platform::MacOs, env(&home)), support);
        let xdg = [("HOME", "/Users/a"), ("XDG_DATA_HOME", "/Users/a/.data")];
        assert_eq!(key_dir_for(Platform::MacOs, env(&xdg)), support);
        // without a home folder there is no key folder, and the error names HOME
        assert_eq!(key_dir_for(Platform::MacOs, env(&xdg[1..])), None);
        assert_eq!(key_dir_for(Platform::MacOs, env(&[("HOME", "")])), None);
        assert_eq!(Platform::MacOs.data_var(), "HOME");
    }

    /// Windows and Linux keep the key folders they had; on Windows a missing folder names
    /// APPDATA, the variable it comes from.
    #[test]
    fn windows_and_linux_keep_their_key_folders() {
        let win = [
            ("APPDATA", "C:/Users/a/AppData/Roaming"),
            ("HOME", "C:/Users/a"),
        ];
        assert_eq!(
            key_dir_for(Platform::Windows, env(&win)),
            Some(PathBuf::from("C:/Users/a/AppData/Roaming/omr"))
        );
        assert_eq!(key_dir_for(Platform::Windows, env(&win[1..])), None);
        assert_eq!(Platform::Windows.data_var(), "APPDATA");

        let linux = [("HOME", "/home/a"), ("XDG_DATA_HOME", "/data/a")];
        assert_eq!(
            key_dir_for(Platform::Linux, env(&linux)),
            Some(PathBuf::from("/data/a/omr"))
        );
        assert_eq!(
            key_dir_for(Platform::Linux, env(&linux[..1])),
            Some(PathBuf::from("/home/a/.local/share/omr"))
        );
        let empty_xdg = [("HOME", "/home/a"), ("XDG_DATA_HOME", "")];
        assert_eq!(
            key_dir_for(Platform::Linux, env(&empty_xdg)),
            Some(PathBuf::from("/home/a/.local/share/omr"))
        );
        assert_eq!(
            key_dir_for(Platform::Linux, env(&linux[1..])),
            Some(PathBuf::from("/data/a/omr"))
        );
        assert_eq!(key_dir_for(Platform::Linux, env(&[])), None);
        assert_eq!(Platform::Linux.data_var(), "HOME");
    }

    /// OMR_KEY_DIR names the key folder on every platform; set but empty, it counts as unset.
    #[test]
    fn omr_key_dir_names_the_folder_on_every_platform() {
        let set = [
            ("OMR_KEY_DIR", "/keys"),
            ("HOME", "/home/a"),
            ("APPDATA", "/roaming"),
            ("XDG_DATA_HOME", "/data"),
        ];
        let empty = [
            ("OMR_KEY_DIR", ""),
            ("HOME", "/home/a"),
            ("APPDATA", "/roaming"),
            ("XDG_DATA_HOME", "/data"),
        ];
        for p in [Platform::Windows, Platform::MacOs, Platform::Linux] {
            assert_eq!(
                key_dir_for(p, env(&set)),
                Some(PathBuf::from("/keys")),
                "{p:?}"
            );
            let data = key_dir_for(p, env(&empty[1..]));
            assert!(data.as_ref().is_some_and(|d| d.ends_with("omr")), "{p:?}");
            assert_eq!(key_dir_for(p, env(&empty)), data, "{p:?}");
        }
    }

    /// The platform is the system the program was built for: a Mac build reads the Mac's
    /// folder.
    #[test]
    fn the_platform_is_the_system_built_for() {
        let p = Platform::current();
        assert_eq!(p == Platform::MacOs, cfg!(target_os = "macos"), "{p:?}");
        assert_eq!(p == Platform::Windows, cfg!(windows), "{p:?}");
    }

    /// The key folder of this crate's own tests ([`key_dir`]): a temporary folder, kept when
    /// they end, as the folder of the whole test process outlives every test.
    pub(super) fn temporary_key_dir() -> PathBuf {
        tempfile::Builder::new()
            .prefix("omr-test-keys-")
            .tempdir()
            .expect("temp dir")
            .keep()
    }

    /// This crate's own tests keep the device key and the checkpoints in a temporary folder,
    /// never in the user's key folder (`OMR_KEY_DIR`, else the user's data folder). The folder
    /// is given once: a second one changes nothing.
    #[test]
    fn this_crates_tests_keep_their_keys_out_of_the_users_key_folder() {
        let used = key_dir().expect("a key folder");
        let users = key_dir_for(Platform::current(), |name| std::env::var_os(name));
        assert_ne!(Some(&used), users.as_ref());
        let other = used.join("other");
        assert_eq!(set_key_dir(other.clone()), Err(other));
        assert_eq!(key_dir(), Some(used));
    }

    /// What a folder holds, by name.
    fn names_in(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A private file whose new contents cannot be written whole (the disk fills part way)
    /// keeps what it held, and no copy of the new contents is left beside it.
    #[test]
    fn a_file_that_cannot_be_written_whole_keeps_what_it_held() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("results.csv");
        write_private(&path, b"student,score\r\n9100000001,27\r\n").unwrap();
        let e = write_private_with(&path, |f| {
            f.write_all(b"student,sc")?;
            Err(std::io::ErrorKind::StorageFull.into())
        })
        .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::StorageFull);
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"student,score\r\n9100000001,27\r\n",
            "the file lost what it held"
        );
        assert_eq!(names_in(dir.path()), ["results.csv"], "a copy was left");
        write_private(&path, b"student,score\r\n9100000001,28\r\n").unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"student,score\r\n9100000001,28\r\n"
        );
        assert_eq!(names_in(dir.path()), ["results.csv"], "a copy was left");
    }

    /// A new private file that cannot be written whole is not left behind half written.
    #[test]
    fn a_new_file_that_cannot_be_written_whole_is_not_left_behind() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("exam-key.json");
        let e = create_private(&path, |f| {
            f.write_all(b"{\"template\":")?;
            Err(std::io::ErrorKind::StorageFull.into())
        })
        .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::StorageFull);
        assert!(
            names_in(dir.path()).is_empty(),
            "{:?}",
            names_in(dir.path())
        );
    }

    /// A file where the key folder goes, or where a folder it is in goes, is named, with what to
    /// do about it, in words: never with the system's error number, nor with the advice for a
    /// folder that cannot be written. The file is left as it was.
    #[test]
    fn a_file_where_the_key_folder_goes_is_named() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("keys");
        std::fs::write(&file, b"notes").unwrap();
        for dir in [file.clone(), file.join("omr")] {
            let e = signer_in(&dir).expect_err("a key folder below a file");
            assert_eq!(
                e.to_string(),
                format!(
                    "project store: device checkpoint key in {}: {} is a file, not a folder; \
                     move or rename that file",
                    dir.display(),
                    file.display()
                )
            );
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"notes", "the file changed");
    }

    /// A key folder that cannot be made (here its name is longer than any system takes) is said
    /// with the system's reason in words, never with its error number, and with what to do about
    /// a folder that cannot be made or written.
    #[test]
    fn a_key_folder_that_cannot_be_made_is_said_in_words() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("k".repeat(300));
        let e = signer_in(&dir)
            .expect_err("a folder whose name is too long")
            .to_string();
        let lead = format!(
            "project store: device checkpoint key in {}: cannot ",
            dir.display()
        );
        assert!(e.starts_with(&lead), "{e}");
        assert!(e.ends_with(&format!("; {REMEDY_KEY_DIR}")), "{e}");
        assert!(!e.contains("(os error"), "{e}");
    }

    /// A checkpoint of the project `project` signed by `signer`, as an exam's store signs one.
    fn signed_checkpoint(signer: &EcdsaP384Signer, project: &str) -> Checkpoint {
        let head_hash = "ab".repeat(48);
        let message = Checkpoint::message(project, 7, &head_hash, 1);
        Checkpoint {
            project: project.into(),
            seq: 7,
            head_hash,
            hlc_ts: 1,
            alg: signer.algorithm().into(),
            key_id: signer.key_id(),
            public_key: signer.public_key(),
            signature: signer.sign(&message).unwrap(),
        }
    }

    /// A file where the key folder keeps its checkpoints (`checkpoints`) is named, with what to
    /// do about it, in words, when a checkpoint is kept and, on Linux and macOS, when one is read
    /// (Windows finds no file below a file: it reads that no checkpoint is held): never with the
    /// system's error number, nor with the advice for a folder that cannot be written. The file
    /// is left as it was; once it is moved, the checkpoint is kept and read again.
    #[test]
    fn a_file_where_the_checkpoints_folder_goes_is_named() {
        let d = tempfile::tempdir().unwrap();
        let keys = d.path().join("keys");
        let signer = signer_in(&keys).unwrap();
        let verifier = DeviceVerifier::new(&signer).unwrap();
        let project = "0190c3e2-5a1b-7c00-8d00-00000000000c";
        let cp = signed_checkpoint(&signer, project);
        let file = keys.join("checkpoints");
        std::fs::write(&file, b"notes").unwrap();
        let named = |what: &str| {
            format!(
                "project store: {what} in {}: {} is a file, not a folder; move or rename that \
                 file",
                file.join(format!("{project}.json")).display(),
                file.display()
            )
        };
        let kept = record_checkpoint_in(&keys, &cp).expect_err("a checkpoint kept below a file");
        assert_eq!(kept.to_string(), named("cannot keep the checkpoint"));
        let read = external_checkpoint_in(&keys, project, &verifier);
        if cfg!(windows) {
            assert!(matches!(read, Ok(None)), "{read:?}");
        } else {
            let e = read.expect_err("a checkpoint read below a file");
            assert_eq!(e.to_string(), named("cannot read the checkpoint"));
        }
        assert_eq!(std::fs::read(&file).unwrap(), b"notes", "the file changed");
        std::fs::rename(&file, keys.join("notes")).unwrap();
        record_checkpoint_in(&keys, &cp).unwrap();
        assert_eq!(
            external_checkpoint_in(&keys, project, &verifier).unwrap(),
            Some(cp)
        );
    }

    /// A checkpoint that cannot be kept or read for another reason (here a folder stands where
    /// its file goes) is said with the system's reason in words, never with its error number; no
    /// copy of it is left behind.
    #[test]
    fn a_checkpoint_that_cannot_be_kept_or_read_is_said_in_words() {
        let d = tempfile::tempdir().unwrap();
        let keys = d.path().join("keys");
        let signer = signer_in(&keys).unwrap();
        let verifier = DeviceVerifier::new(&signer).unwrap();
        let project = "0190c3e2-5a1b-7c00-8d00-00000000000d";
        let path = keys.join("checkpoints").join(format!("{project}.json"));
        std::fs::create_dir_all(&path).unwrap();
        let kept = record_checkpoint_in(&keys, &signed_checkpoint(&signer, project))
            .expect_err("a folder where the checkpoint goes");
        let read = external_checkpoint_in(&keys, project, &verifier)
            .expect_err("a folder where the checkpoint is");
        for (e, what) in [
            (kept, "cannot keep the checkpoint"),
            (read, "cannot read the checkpoint"),
        ] {
            let e = e.to_string();
            let words = e
                .strip_prefix(&format!("project store: {what} in {}: ", path.display()))
                .and_then(|rest| rest.split(';').next())
                .unwrap_or_else(|| panic!("{e}"));
            assert!(
                !words.is_empty() && !words.ends_with('.') && !e.contains("(os error"),
                "{e}"
            );
        }
        assert_eq!(
            names_in(&keys.join("checkpoints")),
            [format!("{project}.json")],
            "a copy was left"
        );
    }
}
