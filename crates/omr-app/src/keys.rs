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
//! macOS; `%APPDATA%\omr` on Windows): see [`key_dir_for`].
//!
//! Deferred (§19.2): the OS key store or TPM, rotation, and certification of device keys by
//! the institution. A checkpoint signed on another device is checked for a consistent
//! signature and its head hash only.

use crate::AppError;
use omr_store::{
    ChainError, Checkpoint, CheckpointSigner, CheckpointVerifier, EcdsaP384Signer, TrustedKeys,
};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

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

/// The folder holding the device key and the external checkpoints on this computer (see
/// [`key_dir_for`]).
pub fn key_dir() -> Option<PathBuf> {
    key_dir_for(Platform::current(), |name| std::env::var_os(name))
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
/// file.
pub fn write_private_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// The device's checkpoint signer, created on first use. Two processes creating it at once
/// agree on one key (the file is linked into place without replacing).
pub fn device_signer() -> Result<EcdsaP384Signer, AppError> {
    let dir = dir_or_err()?;
    let fail = |what: &str, e: &dyn std::fmt::Display| {
        AppError::Store(format!(
            "device checkpoint key in {}: {what}: {e}; {REMEDY_KEY_DIR}",
            dir.display()
        ))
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
            Err(e) => return Err(fail("cannot read the key", &e)),
        }
        create_private_dir(&dir).map_err(|e| fail("cannot create the folder", &e))?;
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
            .map_err(|e| fail("cannot write the key", &e))?;
        let linked = std::fs::hard_link(&tmp, &path);
        let _ = std::fs::remove_file(&tmp);
        match linked {
            Ok(()) => {}
            // Another process created it first: use theirs.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(fail("cannot store the key", &e)),
        }
    }
    Err(AppError::Store(format!(
        "device checkpoint key in {}: could not be created; {REMEDY_KEY_DIR}",
        dir.display()
    )))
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

fn checkpoint_path(project: &str) -> Option<PathBuf> {
    // Project UUIDs only (no path separators can reach the file name).
    if project.is_empty() || !project.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    key_dir().map(|d| d.join("checkpoints").join(format!("{project}.json")))
}

/// The latest checkpoint this device holds for `project`, its signature verified (see
/// [`DeviceVerifier`]; a key replaced since keeps its checkpoints usable). `Ok(None)` when it
/// holds none; an error when the file was altered (SYS-011).
pub fn external_checkpoint(
    project: &str,
    verifier: &DeviceVerifier,
) -> Result<Option<Checkpoint>, AppError> {
    let Some(path) = checkpoint_path(project) else {
        return Ok(None);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(AppError::Store(format!(
                "{}: {e}; {REMEDY_KEY_DIR}",
                path.display()
            )));
        }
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
    let Some(path) = checkpoint_path(&cp.project) else {
        return Ok(());
    };
    let fail = |e: &dyn std::fmt::Display| {
        AppError::Store(format!(
            "cannot keep the checkpoint in {}: {e}; {REMEDY_KEY_DIR}",
            path.display()
        ))
    };
    if let Ok(b) = std::fs::read(&path)
        && let Ok(old) = serde_json::from_slice::<Checkpoint>(&b)
        && old.seq > cp.seq
    {
        return Ok(());
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    create_private_dir(dir).map_err(|e| fail(&e))?;
    let tmp = dir.join(format!(
        "{}.{}.tmp",
        cp.project,
        uuid::Uuid::now_v7().simple()
    ));
    let bytes = serde_json::to_vec(cp).map_err(|e| fail(&e))?;
    write_private_new(&tmp, &bytes).map_err(|e| fail(&e))?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(&e)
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

/// Records `project_dir` as the project of exam `exam` on this device.
pub fn claim_exam(exam: &omr_model::ExamId, project_dir: &Path) -> Result<(), AppError> {
    let Some(path) = registry_path(exam) else {
        return Ok(());
    };
    let me = std::path::absolute(project_dir)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    create_private_dir(dir)?;
    let tmp = dir.join(format!("{exam}.{}.tmp", uuid::Uuid::now_v7().simple()));
    let body = serde_json::json!({"project": me.to_string_lossy()});
    write_private_new(&tmp, body.to_string().as_bytes())?;
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        AppError::from(e)
    })
}

/// Writes `bytes` to `path`, replacing it, as a file private to the user (mode 0600 on Unix,
/// also when it existed with a wider mode): exports, crops and reports hold Restricted data
/// (PDPL, §16.3).
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        o.mode(0o600);
        if let Ok(m) = std::fs::metadata(path)
            && m.permissions().mode() & 0o077 != 0
        {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
        }
    }
    let mut f = o.open(path)?;
    f.write_all(bytes)
}

/// Prepares an export destination (§16.3, SYS-015): refused inside a sync folder or on a
/// network mount (Restricted data must stay on university devices); created private to the
/// user when it does not exist yet (an existing folder keeps its permissions).
pub fn export_dir(dir: &Path) -> Result<(), AppError> {
    if !dir.exists() {
        create_private_dir(dir)?;
    }
    omr_store::location::check_location(dir).map_err(crate::store::store_error)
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
}
