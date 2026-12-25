//! Helpers shared by the tests of the `omr` binary.

use std::path::{Path, PathBuf};

/// Takes away the right to keep a checkpoint in the key folder `keys` until dropped, while the
/// checkpoints kept there can still be read: a file stands where the `checkpoints` folder goes on
/// Windows (which reads that no checkpoint is held below a file), the folder is made read-only
/// elsewhere. `None` where the folder can be written even so (as root).
pub struct Unkeepable(PathBuf);

impl Unkeepable {
    pub fn new(keys: &Path) -> Option<Self> {
        let made = Unkeepable(keys.to_path_buf());
        let dir = keys.join("checkpoints");
        #[cfg(windows)]
        {
            std::fs::rename(&dir, keys.join("checkpoints.aside")).unwrap();
            std::fs::write(&dir, b"notes").unwrap();
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
        }
        let probe = dir.join("probe");
        let writable = std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        (!writable).then_some(made)
    }
}

impl Drop for Unkeepable {
    fn drop(&mut self) {
        let dir = self.0.join("checkpoints");
        #[cfg(windows)]
        {
            let _ = std::fs::remove_file(&dir);
            let _ = std::fs::rename(self.0.join("checkpoints.aside"), &dir);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
        }
    }
}
