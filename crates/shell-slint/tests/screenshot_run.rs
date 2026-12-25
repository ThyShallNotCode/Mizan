//! `omr-desktop --screenshot` run as the program, as the README and CI run it: headless (the
//! software renderer, no display), with Mizan's own data folder (`OMR_KEY_DIR`) in a temporary
//! folder, never the user's.

use std::process::Command;

/// Screenshots of an exams folder write no preferences: the exams folder Mizan opens next time
/// stays the one the user chose, not the folder that was rendered.
#[test]
fn a_screenshot_run_saves_no_preferences() {
    let tmp = tempfile::tempdir().expect("temp dir");
    let (data, exams, shots) = (
        tmp.path().join("data"),
        tmp.path().join("exams"),
        tmp.path().join("shots"),
    );
    std::fs::create_dir(&exams).expect("an empty exams folder");
    let out = Command::new(env!("CARGO_BIN_EXE_omr-desktop"))
        .arg("--workspace")
        .arg(&exams)
        .arg("--screenshot")
        .arg(&shots)
        .args(["--shots", "exams-empty"])
        .env("OMR_KEY_DIR", &data)
        .output()
        .expect("run omr-desktop");
    assert!(out.status.success(), "{out:?}");
    for theme in ["light", "dark"] {
        let png = shots.join(format!("exams-empty-{theme}.png"));
        assert!(png.is_file(), "{}", png.display());
    }
    assert!(
        !data.join("desktop.json").exists(),
        "the preferences were written"
    );
}
