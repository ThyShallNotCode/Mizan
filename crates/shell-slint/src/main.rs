//! `omr-desktop`: the Slint shell (spec §5.2). Binding and blitting only; logic lives in `omr-app`.
//!
//! ```text
//! omr-desktop                                the last workspace (else ~/OMR Exams)
//! omr-desktop --demo                         invented demo data (a banner says so)
//! omr-desktop --project <dir>                one graded exam (its folder or project.omrproj)
//! omr-desktop --workspace <dir>              every graded exam below a folder
//! omr-desktop --version                      which build this is, as `omr --version` says it
//! omr-desktop --grade <scans…> --template iau-ccsit-v1 | --spec spec.json --questions N
//!             [--key key.csv | --infer-key] [--roster r.csv|.xlsx] [--clo clo.csv]
//!             [--out DIR] …                  grades in the background, live on the Scan screen
//! any of these + --screenshot <dir> [--theme light|dark] [--size WxH] [--shots a,b]
//!             [--remark <graded.xlsx… | folder>] [--remark-setup <…>]   the Remark screens
//!             [--new-exam <scans folder>]    the New-exam card made from an exam's files
//! ```
//!
//! The generated UI code lives in the library (`shell_slint::ui`, the audited R6 exception);
//! this binary has no generated code, so it forbids unsafe code outright. File reads of the
//! definition inputs, the grading worker thread and everything the window asks of the operating
//! system (native file dialogs, the file manager, the demo in a second window, the preferences
//! file) live here (rule R4: binaries may); the library only describes them (`shell_slint::host`).
#![forbid(unsafe_code)]
// Windows release builds are GUI programs: no console window opens behind the app. Messages a
// user must see also go to a small window (`tell`), as they do in a macOS release build that
// Finder, the Dock or Launchpad started, with no terminal; debug builds, and a macOS release
// build started from a terminal, print them only.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use omr_app::GradeOptions;
use omr_app::define;
use omr_app::exam::ExamDefinition;
use omr_app::keys::Platform;
use shell_slint::app_backend::{
    AppBackend, GradeRequest, JobEvent, Spawn, definition_note, run_grading,
};
use shell_slint::backend::{Backend, Unclosed};
use shell_slint::bind::Shell;
use shell_slint::demo::DemoBackend;
use shell_slint::host::{DemoStart, Host, Pick, PickKind, PickRequest, Prefs};
use shell_slint::screenshot;
use shell_slint::ui::{AppWindow, Page, Theme};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const USAGE: &str = "usage: omr-desktop [--demo | --project <dir> | --workspace <dir> | --grade <scans…> GRADE]
                   [--operator <name>] [--theme light|dark]
                   [--screenshot <dir> [--size WxH] [--shots name,name] [--remark <xlsx…>]
                    [--new-exam <scans folder>]]
  (no source)          the workspace used last time, else ~/OMR Exams (created, private)
  --demo               invented demo data, with a banner (nothing is read or written; the
                       default of --screenshot)
  --project <dir>      open one graded exam: its folder or its project.omrproj
  --workspace <dir>    list every graded exam below <dir> (folders holding project.omrproj)
  --grade <scans…>     grade scan files or folders into a new project, live on the Scan screen
  GRADE: --template iau-ccsit-v1 | --spec spec.json, --questions N, [--options N] [--forms A,B]
         [--key key.csv | --infer-key] [--roster roster.csv|.xlsx] [--clo clo.csv]
         [--title T] [--course C] [--term T] [--cancel-mode erase_only|cross_cancels|fill_cancels_check]
         [--multi-review never|always|high_stakes] [--high-stakes] [--id-scheme iau|pnu|ksu|digits:N]
         [--out DIR] (default: a new folder named after the course and title) [--threads N]
  --operator <name>    reviewer recorded in the audit events (default: the name saved in
                       Settings, else your account name)
  --screenshot <dir>   render every screen headlessly (software renderer, 1440x900) to PNGs
  --size <WxH>         screenshot window size, e.g. 1280x800 (the smallest supported)
  --shots <names>      only these screens, e.g. review,results
  --remark <xlsx…>     Remark's graded workbooks (files or a folder) for the Remark screens:
                       exams-remark, setup-remark, results-remark (real exams only)
  --remark-setup <xlsx…>  other workbooks for setup-remark (the first exam they apply to)
  --new-exam <scans>   the scans folder of an exam to grade, with key.csv, roster.csv and
                       clo.csv beside it, for the New-exam card: exams-new-ask,
                       exams-new-ready (real exams only; --id-scheme is typed on the ready card)
  --theme <t>          light or dark (screenshots: both when omitted)
  -V, --version        say which build this is (its version, then its commit or that it was
                       built from source), and start nothing";

#[derive(Default)]
struct Grade {
    inputs: Vec<PathBuf>,
    template: Option<String>,
    spec: Option<PathBuf>,
    questions: Option<u16>,
    options: Option<u8>,
    forms: Option<Vec<String>>,
    key: Option<PathBuf>,
    infer_key: bool,
    roster: Option<PathBuf>,
    clo: Option<PathBuf>,
    title: Option<String>,
    course: Option<String>,
    term: Option<String>,
    cancel_mode: Option<String>,
    multi_review: Option<String>,
    high_stakes: bool,
    id_scheme: Option<String>,
    out: Option<PathBuf>,
    threads: usize,
}

enum Source {
    /// No source given: the last workspace, else the default one.
    Default,
    Demo,
    Project(PathBuf),
    Workspace(PathBuf),
    Grade(Box<Grade>),
}

struct Args {
    source: Source,
    operator: Option<String>,
    screenshot: Option<PathBuf>,
    theme: Option<bool>,
    size: Option<(u32, u32)>,
    shots: Option<Vec<String>>,
    /// `--remark`: Remark's graded workbooks (files, or a folder of them) for the Remark
    /// screenshots (the import on the New-exam form and in Setup, the parallel run).
    remark: Vec<PathBuf>,
    /// `--remark-setup`: the workbooks for Setup's import shot (the first exam they apply to).
    remark_setup: Vec<PathBuf>,
    /// `--new-exam`: the scans folder of an exam to grade (its files beside it), for the
    /// New-exam card's screenshots.
    new_exam: Option<PathBuf>,
    /// `--id-scheme` with `--new-exam`: typed on the ready card.
    card_id_scheme: String,
    /// `--workspace` given together with `--grade`: list it beside the new exam.
    workspace: Option<PathBuf>,
    /// `--version`: say which build this is, and start nothing.
    version: bool,
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    (w >= 320 && h >= 240 && w <= 7680 && h <= 4320).then_some((w, h))
}

/// Whether `arg`, on `platform`, is the process serial number (`-psn_0_123456`) that macOS can
/// add when Finder, the Dock or Launchpad start the app, notably at its first start after the
/// prompt about an app downloaded from the internet. Nobody typed it: [`parse`] passes over it.
/// Elsewhere it is an unknown argument, refused like any other.
fn is_process_serial_number(arg: &str, platform: Platform) -> bool {
    platform == Platform::MacOs && arg.starts_with("-psn_")
}

/// The start options in `args` (the program's name left out) on `platform`.
fn parse(args: impl Iterator<Item = String>, platform: Platform) -> Result<Args, String> {
    let mut args = args
        .filter(|a| !is_process_serial_number(a, platform))
        .peekable();
    let mut out = Args {
        source: Source::Default,
        operator: None,
        screenshot: None,
        theme: None,
        size: None,
        shots: None,
        remark: Vec::new(),
        remark_setup: Vec::new(),
        new_exam: None,
        card_id_scheme: String::new(),
        workspace: None,
        version: false,
    };
    let mut g = Grade::default();
    let mut grading = false;
    let mut sources = 0;
    while let Some(a) = args.next() {
        let mut value = |flag: &str| {
            args.next()
                .filter(|v| !v.starts_with("--"))
                .ok_or(format!("{flag} needs a value"))
        };
        match a.as_str() {
            "--demo" => {
                out.source = Source::Demo;
                sources += 1;
            }
            "--project" => {
                out.source = Source::Project(value("--project")?.into());
                sources += 1;
            }
            "--workspace" => out.workspace = Some(value("--workspace")?.into()),
            "--grade" => {
                grading = true;
                sources += 1;
                while let Some(p) = args.next_if(|v| !v.starts_with("--")) {
                    g.inputs.push(p.into());
                }
                if g.inputs.is_empty() {
                    return Err("--grade needs scan files or folders".into());
                }
            }
            "--template" => g.template = Some(value("--template")?),
            "--spec" => g.spec = Some(value("--spec")?.into()),
            "--questions" => {
                let v = value("--questions")?;
                g.questions = Some(
                    v.parse()
                        .map_err(|_| format!("--questions must be a number, not {v:?}"))?,
                );
            }
            "--options" => {
                let v = value("--options")?;
                g.options = Some(
                    v.parse()
                        .map_err(|_| format!("--options must be a number, not {v:?}"))?,
                );
            }
            "--forms" => {
                g.forms = Some(
                    value("--forms")?
                        .split(',')
                        .map(|f| f.trim().to_uppercase())
                        .filter(|f| !f.is_empty())
                        .collect(),
                )
            }
            "--key" => g.key = Some(value("--key")?.into()),
            "--infer-key" => g.infer_key = true,
            "--roster" => g.roster = Some(value("--roster")?.into()),
            "--clo" => g.clo = Some(value("--clo")?.into()),
            "--title" => g.title = Some(value("--title")?),
            "--course" => g.course = Some(value("--course")?),
            "--term" => g.term = Some(value("--term")?),
            "--cancel-mode" => g.cancel_mode = Some(value("--cancel-mode")?),
            "--multi-review" => g.multi_review = Some(value("--multi-review")?),
            "--high-stakes" => g.high_stakes = true,
            "--id-scheme" => g.id_scheme = Some(value("--id-scheme")?),
            "--out" => g.out = Some(value("--out")?.into()),
            "--threads" => {
                let v = value("--threads")?;
                g.threads = v
                    .parse()
                    .map_err(|_| format!("--threads must be a number, not {v:?}"))?;
            }
            "--operator" => out.operator = Some(value("--operator")?),
            "--screenshot" => out.screenshot = Some(value("--screenshot")?.into()),
            "--theme" => {
                out.theme = Some(match value("--theme")?.as_str() {
                    "light" => false,
                    "dark" => true,
                    other => return Err(format!("--theme must be light or dark, not {other:?}")),
                })
            }
            "--size" => {
                let v = value("--size")?;
                out.size = Some(
                    parse_size(&v).ok_or(format!("--size must look like 1280x800, not {v:?}"))?,
                );
            }
            "--shots" => {
                out.shots = Some(
                    value("--shots")?
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .collect(),
                )
            }
            "--remark" | "--remark-setup" => {
                let list = if a == "--remark" {
                    &mut out.remark
                } else {
                    &mut out.remark_setup
                };
                while let Some(p) = args.next_if(|v| !v.starts_with("--")) {
                    list.push(p.into());
                }
                if list.is_empty() {
                    return Err(format!(
                        "{a} needs Remark's graded workbooks (.xlsx) or their folder"
                    ));
                }
            }
            "--new-exam" => out.new_exam = Some(value("--new-exam")?.into()),
            "-h" | "--help" => return Err(String::new()),
            "-V" | "--version" => {
                out.version = true;
                return Ok(out);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    if sources > 1 {
        return Err(
            "give one of --demo, --project or --grade (--workspace may join --grade)".into(),
        );
    }
    if out.new_exam.is_some() && !grading {
        out.card_id_scheme = g.id_scheme.clone().unwrap_or_default();
    }
    if grading {
        out.source = Source::Grade(Box::new(g));
    } else if let (Source::Default, Some(w)) = (&out.source, &out.workspace) {
        out.source = Source::Workspace(w.clone());
    } else if matches!(out.source, Source::Default) && out.screenshot.is_some() {
        // screenshots of nothing in particular are of the demo data, never of a real
        // workspace that happens to be the last one used
        out.source = Source::Demo;
    }
    Ok(out)
}

/// What `--version` says, as `omr --version` says it: the program, the build's version, then
/// whether it is a test build and its commit, or that it was built from source.
fn version_line() -> String {
    format!("omr-desktop {}", omr_app::build::current().version_text())
}

/// The exam definition of `--grade` (the same rules as `omr grade` and the New-exam form).
fn definition(g: &Grade) -> Result<ExamDefinition, String> {
    let questions = g
        .questions
        .ok_or("--grade needs --questions N (the questions this exam uses)")?;
    let sheet = match (&g.template, &g.spec) {
        (Some(t), None) => define::Sheet::Template(t.clone()),
        (None, Some(p)) => define::Sheet::Spec(p.clone()),
        _ => return Err("--grade needs --template iau-ccsit-v1 or --spec spec.json".into()),
    };
    let mut i = define::Inputs::new(sheet, questions);
    i.options = g.options;
    i.forms = g.forms.clone();
    i.key = g.key.clone();
    i.infer_key = g.infer_key;
    i.roster = g.roster.clone();
    i.clo = g.clo.clone();
    i.title = g.title.clone();
    i.course = g.course.clone();
    i.term = g.term.clone();
    i.cancel_mode = g.cancel_mode.clone();
    i.multi_review = g.multi_review.clone();
    i.high_stakes = g.high_stakes;
    i.id_scheme = g.id_scheme.clone();
    let (d, warnings) = define::define(&i).map_err(|e| e.to_string())?;
    for w in warnings {
        eprintln!("{}", warning_line(&w));
    }
    Ok(d)
}

/// A warning of `--grade`'s definition as the console says it: as a new exam's Scan log says
/// it ([`definition_note`]), after the program's name.
fn warning_line(w: &str) -> String {
    format!("omr-desktop: {}", definition_note(w))
}

/// `--out`, or a new folder named after the course and title below the workspace (or here).
fn out_dir(g: &Grade, d: &ExamDefinition, workspace: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(o) = &g.out {
        if o.join("project.omrproj").exists() {
            return Err(format!(
                "{} already holds a graded exam; give a new --out folder, or open it with --project",
                o.display()
            ));
        }
        return Ok(o.clone());
    }
    let base = workspace.map_or_else(|| PathBuf::from("."), Path::to_path_buf);
    Ok(define::new_exam_dir(&base, d))
}

/// The principal recorded in the audit trail: `--operator`, else the name saved in Settings,
/// else the system's user name (`USER`; Windows sets `USERNAME`), else "operator". The core
/// validates each (`omr_app::app::operator_principal`): a bad `--operator` is refused in words
/// that name no flag (the window says them), a saved or system name that is no valid name is
/// passed over.
fn operator_principal(
    flag: Option<&str>,
    saved: Option<&str>,
    user: Option<String>,
    username: Option<String>,
) -> Result<String, String> {
    if let Some(f) = flag {
        return omr_app::app::operator_principal(f).map_err(|e| {
            format!(
                "Mizan was started with a name it cannot record in the audit trail: {}",
                e.message()
            )
        });
    }
    Ok([saved.map(str::to_string), user, username]
        .into_iter()
        .flatten()
        .find_map(|n| omr_app::app::operator_principal(&n).ok())
        .unwrap_or_else(|| "principal:operator".to_string()))
}

fn operator(a: &Args, prefs: &Prefs) -> Result<String, String> {
    operator_principal(
        a.operator.as_deref(),
        prefs.operator.as_deref(),
        std::env::var("USER").ok(),
        std::env::var("USERNAME").ok(),
    )
}

enum Built {
    Demo(Rc<RefCell<DemoBackend>>),
    App(Rc<RefCell<AppBackend>>),
}

impl Built {
    fn dynamic(&self) -> Rc<RefCell<dyn Backend>> {
        match self {
            Built::Demo(d) => d.clone(),
            Built::App(a) => a.clone(),
        }
    }
}

/// Background work of the real backend (adding scans) runs on threads this binary owns (R4).
fn spawner() -> Spawn {
    Box::new(|work| {
        std::thread::Builder::new()
            .name("omr-append".into())
            .spawn(work)
            .map(|_| ())
            .map_err(unstarted)
    })
}

/// Why a thread of this program could not start (`e`), as the window says it after "Cannot
/// start the grading worker": in the system's words without their number.
fn unstarted(e: std::io::Error) -> String {
    shell_slint::app_backend::system_words(&e.to_string())
}

fn app(mut backend: AppBackend) -> Built {
    backend.set_spawner(spawner());
    Built::App(Rc::new(RefCell::new(backend)))
}

/// The desktop's own preferences file (the last workspace, the folders the file dialogs opened
/// last, …), in the private data folder.
fn settings_file() -> Option<PathBuf> {
    omr_app::keys::key_dir().map(|d| d.join("desktop.json"))
}

/// The preferences saved last time; the defaults when there are none or they are unreadable.
fn load_prefs() -> Prefs {
    settings_file()
        .and_then(|f| std::fs::read(f).ok())
        .map(|b| Prefs::from_json(&b))
        .unwrap_or_default()
}

/// Saves the preferences, readable by the user only: why not, in words, when they could not be
/// saved (the window says it).
fn save_prefs(p: &Prefs) -> Result<(), String> {
    save_prefs_to(settings_file(), p)
}

/// Saves the preferences into `file` (`None`: this account has no data folder), its folder made
/// private to the user when missing: why not, in the system's words, when they could not be.
fn save_prefs_to(file: Option<PathBuf>, p: &Prefs) -> Result<(), String> {
    let f = file.ok_or("this account has no folder for Mizan's own data")?;
    let words = |e: std::io::Error| shell_slint::app_backend::system_words(&e.to_string());
    if let Some(d) = f.parent() {
        omr_app::keys::create_private_dir(d).map_err(words)?;
    }
    omr_app::keys::write_private(&f, &p.to_json()).map_err(words)
}

/// Remembers `w` as the workspace to open next time: why that could not be saved, if it could
/// not.
fn remember_workspace(prefs: &mut Prefs, w: &Path) -> Result<(), String> {
    let Ok(abs) = std::path::absolute(w) else {
        return Ok(());
    };
    prefs.remember_workspace(abs);
    save_prefs(prefs)
}

/// The workspace of a launch without a source: the last one if it still exists, else
/// `~/OMR Exams` (created private to the user: it will hold Restricted data).
fn default_workspace(prefs: &Prefs) -> Result<PathBuf, String> {
    if let Some(w) = prefs.workspace.clone().filter(|w| w.is_dir()) {
        return Ok(w);
    }
    exams_folder_in(std::env::var_os(if cfg!(windows) {
        "USERPROFILE"
    } else {
        "HOME"
    }))
}

/// `OMR Exams` in the home folder `home`, created when missing. Its refusal is said in a
/// window to someone who started Mizan without a command line: it names no flag.
fn exams_folder_in(home: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    let home = home
        .filter(|h| !h.is_empty())
        .ok_or("This account has no home folder, so Mizan has nowhere to keep your exams")?;
    let w = PathBuf::from(home).join("OMR Exams");
    omr_app::keys::create_private_dir(&w).map_err(|e| {
        format!(
            "{}: {}. Mizan keeps your exams in this folder: check that you can create folders \
             in your home folder",
            w.display(),
            shell_slint::app_backend::system_words(&e.to_string())
        )
    })?;
    Ok(w)
}

/// Why Mizan cannot start: what the window says, and what only a command line can use (its
/// flags), said on the console alone.
#[derive(Debug)]
struct StartError {
    text: String,
    console: &'static str,
}

impl From<String> for StartError {
    fn from(text: String) -> Self {
        Self { text, console: "" }
    }
}

/// Why `out`, the folder `--grade` grades into, could not be made (`e`): the folder and the
/// system's words without their number; what the option takes on the console only.
fn out_refused(out: &Path, e: std::io::Error) -> StartError {
    StartError {
        text: format!(
            "{}: {}",
            out.display(),
            shell_slint::app_backend::system_words(&e.to_string())
        ),
        console: "; give a writable --out folder",
    }
}

/// The backend of the start options `a`; whether it starts on a grading run; and why the
/// preferences could not be saved when the exams folder it opens could not be remembered. A
/// screenshot run remembers no exams folder: the one Mizan opens next time stays as it was.
fn backend(a: &Args, prefs: &mut Prefs) -> Result<(Built, bool, Option<String>), StartError> {
    // only a name given on the command line is refused: its flag is said there
    let op = operator(a, prefs).map_err(|text| StartError {
        text,
        console: "; give another name with --operator",
    })?;
    let remember = |prefs: &mut Prefs, w: &Path| {
        a.screenshot
            .is_none()
            .then(|| remember_workspace(prefs, w).err())
            .flatten()
    };
    Ok(match &a.source {
        Source::Demo => (
            Built::Demo(Rc::new(RefCell::new(DemoBackend::new()))),
            false,
            None,
        ),
        Source::Project(p) => {
            let b = AppBackend::project(p, &op)?;
            let unsaved = shell_slint::app_backend::project_dir(p)
                .parent()
                .and_then(Path::parent)
                .and_then(|w| remember(prefs, w));
            (app(b), false, unsaved)
        }
        Source::Default => {
            // the exams folder Mizan keeps: a command line may give another one
            let w = default_workspace(prefs).map_err(|text| StartError {
                text,
                console: " (or give the exams folder with --workspace DIR)",
            })?;
            let unsaved = remember(prefs, &w);
            (app(AppBackend::workspace(&w, &op)), false, unsaved)
        }
        Source::Workspace(w) => {
            if !w.is_dir() {
                return Err(format!(
                    "{}: no such folder; give the folder that holds the exam folders",
                    w.display()
                )
                .into());
            }
            let unsaved = remember(prefs, w);
            (app(AppBackend::workspace(w, &op)), false, unsaved)
        }
        Source::Grade(g) => {
            let def = definition(g)?;
            let out = out_dir(g, &def, a.workspace.as_deref())?;
            std::fs::create_dir_all(&out).map_err(|e| out_refused(&out, e))?;
            let cancel = omr_app::Cancel::default();
            let req = GradeRequest {
                definition: def.clone(),
                inputs: g.inputs.clone(),
                key_sheets: Vec::new(),
                options: GradeOptions {
                    threads: g.threads,
                    project_dir: Some(out.join("project.omrproj")),
                    snapshot_utc: None,
                    operator: op.clone(),
                    max_pages: None,
                    cancel: cancel.clone(),
                },
                // as `omr grade --out` writes them, unless Settings switched them off
                export_to: prefs.auto_export.then(|| out.clone()),
            };
            let (tx, rx) = std::sync::mpsc::channel::<JobEvent>();
            std::thread::Builder::new()
                .name("omr-grade".into())
                .spawn(move || run_grading(req, tx))
                .map_err(|e| format!("cannot start the grading worker: {}", unstarted(e)))?;
            (
                app(AppBackend::grading(
                    &def,
                    rx,
                    cancel,
                    a.workspace.as_deref(),
                    &op,
                )),
                true,
                None,
            )
        }
    })
}

/// Whether [`tell`] also shows its message in a window on `platform`, in a release build when
/// `release`, with stderr a terminal when `stderr_is_terminal` and a display to open a window
/// in when `has_display` ([`has_display`], Linux only). On Windows always: its release build is
/// a GUI program, with no console to print to. On macOS only when stderr is no terminal: what
/// an app started from Finder, the Dock or Launchpad prints goes to /dev/null and reaches no
/// one, while from a terminal the user reads it there, and a window would only repeat it and
/// keep the terminal waiting until it is closed. On Linux the same, the applications menu
/// starting Mizan with no terminal, when there is a display: with none, no window could open.
/// Debug builds, run from a terminal, print it only.
fn tells_in_a_window(
    platform: Platform,
    release: bool,
    stderr_is_terminal: bool,
    has_display: bool,
) -> bool {
    release
        && match platform {
            Platform::Windows => true,
            Platform::MacOs => !stderr_is_terminal,
            Platform::Linux => !stderr_is_terminal && has_display,
        }
}

/// Whether there is a display for a window to open in: `x11` (DISPLAY) or `wayland`
/// (WAYLAND_DISPLAY) set and not empty.
fn has_display(x11: Option<&std::ffi::OsStr>, wayland: Option<&std::ffi::OsStr>) -> bool {
    [x11, wayland].into_iter().flatten().any(|v| !v.is_empty())
}

/// Prints `text` to stderr and, where nobody would read it there ([`tells_in_a_window`]: a
/// Windows release build, or a macOS or Linux release build whose stderr is no terminal), also
/// shows it in a window, so a user who started Mizan from the Start menu, Explorer, Finder, the
/// Dock, Launchpad or the applications menu sees why it stopped. When no window of the app can
/// open or run, the system's own message box shows it ([`show_in_a_window`]). `console` adds
/// what only a command line can use (its flags), printed after `text` and never shown in the
/// window.
fn tell(heading: &str, text: &str, console: &str) {
    eprintln!("{}", console_line(text, console));
    let window = tells_in_a_window(
        Platform::current(),
        !cfg!(debug_assertions),
        std::io::stderr().is_terminal(),
        has_display(
            std::env::var_os("DISPLAY").as_deref(),
            std::env::var_os("WAYLAND_DISPLAY").as_deref(),
        ),
    );
    if window {
        show_in_a_window(heading, text, message_box);
    }
}

/// What [`tell`] prints: `text` without the direction marks the window gives a folder or an
/// exam's name written in Arabic ([`shell_slint::bidi::plain`]), then `console`.
fn console_line(text: &str, console: &str) -> String {
    format!("{}{console}", shell_slint::bidi::plain(text))
}

/// Shows `text` under `heading` in a window of Mizan until it is closed. When no window of the
/// app can open or run (often the very reason Mizan stopped; after a fault in the window, the
/// toolkit's event loop is gone with it), `fallback` shows it: the system's own message box
/// ([`message_box`]).
fn show_in_a_window(heading: &str, text: &str, fallback: impl FnOnce(&str, &str)) {
    let Ok(w) = shell_slint::ui::ErrorWindow::new() else {
        fallback(heading, text);
        return;
    };
    w.set_heading(heading.into());
    w.set_message(text.into());
    let weak = w.as_weak();
    w.on_close_requested(move || {
        if let Some(w) = weak.upgrade() {
            let _ = w.hide();
        }
    });
    if w.run().is_err() {
        fallback(heading, text);
    }
}

/// The system's own message box: `text` under `heading`, with one button.
fn message_box(heading: &str, text: &str) {
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(heading)
        .set_description(text)
        .set_buttons(rfd::MessageButtons::Ok)
        .show();
}

/// The heading and the text of the window that says Mizan stopped on a fault in the program
/// ([`guarded`]).
const STOPPED: (&str, &str) = (
    "Mizan stopped",
    "Mizan stopped because of a fault in the program. Start it again and open the exam to see \
     what was saved.",
);

/// Runs `body`, the whole of Mizan's run, and gives its exit code. A fault in the program (a
/// panic on this thread, the one that runs the window) ends Mizan with a failure once `stopped`
/// has said so in plain words ([`STOPPED`]). Nothing about the fault is written down; the
/// console shows the program's own message, as before.
fn guarded(body: impl FnOnce() -> ExitCode, stopped: impl FnOnce(&str, &str)) -> ExitCode {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)) {
        Ok(code) => code,
        Err(_) => {
            let (heading, text) = STOPPED;
            stopped(heading, text);
            ExitCode::FAILURE
        }
    }
}

/// What Mizan says once its window has closed when it could not save everything: a background
/// run that did not stop in time (`timed_out`), or exams that could not be saved and closed
/// (`unclosed`), each with why, as the console says it too, then what to do. An exam that was
/// saved, only this computer's copy of its checkpoint not kept, is said apart: nothing in it
/// needs checking. Nothing when everything was saved.
fn close_report(timed_out: bool, unclosed: &[Unclosed]) -> Option<(&'static str, String)> {
    if !timed_out && unclosed.is_empty() {
        return None;
    }
    let lines = |saved: bool| {
        unclosed
            .iter()
            .filter(|u| u.saved == saved)
            .map(|u| u.line.as_str())
            .collect::<Vec<_>>()
    };
    let (unsaved, saved) = (lines(false), lines(true));
    let mut said = Vec::new();
    if !unsaved.is_empty() {
        said.push(format!(
            "Not saved and closed properly:\n{}",
            unsaved.join("\n")
        ));
    }
    if !saved.is_empty() {
        said.push(format!(
            "Saved, but this computer's copy of the exam's checkpoint was not kept:\n{}",
            saved.join("\n")
        ));
    }
    if timed_out && !unclosed.is_empty() {
        said.push("A background run did not stop in time.".to_string());
    }
    if timed_out || !unsaved.is_empty() {
        said.push(
            if unsaved.len() > 1 {
                "Open each exam again and check its last decisions."
            } else {
                "Open the exam again and check its last decisions."
            }
            .to_string(),
        );
    }
    Some(("Mizan could not finish saving", said.join("\n\n")))
}

/// An exam that could not be saved and closed once the window had closed (`u`), as the console
/// says it before [`close_report`] does, under the same heading: one that was saved, only this
/// computer's copy of its checkpoint not kept, is said so. Without the direction marks the
/// window gives a folder in Arabic ([`shell_slint::bidi::plain`]).
fn unclosed_console(u: &Unclosed) -> String {
    let heading = if u.saved {
        "saved, but this computer's copy of the exam's checkpoint was not kept"
    } else {
        "not saved and closed properly"
    };
    format!(
        "omr-desktop: {heading}: {}",
        shell_slint::bidi::plain(&u.line)
    )
}

fn main() -> ExitCode {
    guarded(
        || run(std::env::args().skip(1), tell),
        |heading, text| tell(heading, text, ""),
    )
}

/// Mizan's run: the start options `given` (the program's arguments), then the exams and the
/// window, or the screenshots. What the run says itself (the usage, `--version`'s line, why it
/// cannot start or could not take its screenshots) goes through `tell`, as [`tell`] says it.
fn run(given: impl Iterator<Item = String>, tell: impl Fn(&str, &str, &str)) -> ExitCode {
    let args = match parse(given, Platform::current()) {
        Ok(a) => a,
        Err(e) if e.is_empty() => {
            tell("Mizan", USAGE, "");
            return ExitCode::SUCCESS;
        }
        // the start options were typed on a command line: its usage says them
        Err(e) => {
            tell(
                "Mizan cannot start",
                &format!("omr-desktop: {e}\n\n{USAGE}"),
                "",
            );
            return ExitCode::from(2);
        }
    };
    if args.version {
        tell("Mizan", &version_line(), "");
        return ExitCode::SUCCESS;
    }
    let mut prefs = load_prefs();
    let (built, live, unsaved) = match backend(&args, &mut prefs) {
        Ok(b) => b,
        Err(e) => {
            tell("Mizan cannot start", &e.text, e.console);
            return ExitCode::FAILURE;
        }
    };
    if let Some(dir) = &args.screenshot {
        return screenshots(&args, dir, &built, &tell);
    }
    match run_windowed(args.theme, built.dynamic(), live, prefs, unsaved) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            // R10: the windowing system is missing (no display, no X11 or Wayland session)
            tell(
                "Mizan cannot start",
                &format!(
                    "Mizan cannot open a window ({e}). Start it from a desktop session \
                     (Windows, macOS, or Linux with X11 or Wayland)"
                ),
                "; on a server, render the screens to PNG files with omr-desktop --screenshot \
                 DIR, or use the omr command line",
            );
            ExitCode::FAILURE
        }
    }
}

/// Renders the screenshots of the start options `args` into `dir`. Why they could not be taken
/// goes through `tell` ([`run`]).
fn screenshots(
    args: &Args,
    dir: &Path,
    built: &Built,
    tell: impl Fn(&str, &str, &str),
) -> ExitCode {
    let failed = |text: &str, console: &str| {
        tell("Mizan could not take the screenshots", text, console);
        ExitCode::FAILURE
    };
    let themes: Vec<bool> = match args.theme {
        Some(t) => vec![t],
        None => vec![false, true],
    };
    let size = args.size.unwrap_or((screenshot::WIDTH, screenshot::HEIGHT));
    let shots = match built {
        Built::Demo(_) => screenshot::SHOTS.to_vec(),
        Built::App(a) => {
            // a grading run is captured once it has finished (the Scan screen then shows the
            // whole batch); screenshots stay deterministic
            while a.borrow().grading_in_progress() {
                a.borrow_mut().pump();
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            if let Some(e) = a.borrow().grading_error() {
                return failed(&format!("The grading failed: {e}"), "");
            }
            let mut shots = screenshot::real_shots(&*a.borrow());
            if !args.remark.is_empty() {
                shots.extend(screenshot::remark_shots());
            }
            if args.new_exam.is_some() {
                shots.extend(screenshot::card_shots());
            }
            // the run that ended says so
            if matches!(args.source, Source::Grade(_)) {
                shots.push(screenshot::notice_shot());
            }
            shots
        }
    };
    let card = match args
        .new_exam
        .as_deref()
        .map(|d| card_files(d, &args.card_id_scheme))
        .transpose()
    {
        Ok(c) => c,
        Err(e) => return failed(&e.text, e.console),
    };
    let files = match (workbooks(&args.remark), workbooks(&args.remark_setup)) {
        (Ok(workbooks), Ok(setup)) => screenshot::ShotFiles {
            workbooks,
            setup,
            card,
        },
        (Err(e), _) | (_, Err(e)) => return failed(&e, ""),
    };
    match screenshot::render_shots_with(
        dir,
        &themes,
        size,
        built.dynamic(),
        &shots,
        args.shots.as_deref(),
        &files,
    ) {
        Ok(paths) => {
            for p in paths {
                println!("{}", p.display());
            }
            ExitCode::SUCCESS
        }
        Err(e) => failed(&e, ""),
    }
}

/// The workbooks of `--remark`: files as given, a folder's `.xlsx` files in name order (the
/// binary lists the folder, R4) without a Mac's `._` companions (`ingest::is_appledouble`).
fn workbooks(given: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for p in given {
        if p.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(p)
                .map_err(|e| {
                    format!(
                        "{}: {e}; give the folder of Remark's workbooks",
                        p.display()
                    )
                })?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|f| {
                    f.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| x.eq_ignore_ascii_case("xlsx"))
                        && !omr_app::ingest::is_appledouble(f)
                })
                .collect();
            files.sort();
            out.extend(files);
        } else {
            out.push(p.clone());
        }
    }
    Ok(out)
}

/// The files of `--new-exam <scans folder>`: the folder, and `key.csv`, `roster.csv` and
/// `clo.csv` beside it; `id_scheme` is typed on the ready card. A file that is not there is
/// named; what the option takes is said on the console only.
fn card_files(scans: &Path, id_scheme: &str) -> Result<screenshot::CardFiles, StartError> {
    let beside = scans.parent().unwrap_or(Path::new("."));
    let files = screenshot::CardFiles {
        scans: vec![scans.to_path_buf()],
        key: beside.join("key.csv"),
        roster: beside.join("roster.csv"),
        clo: beside.join("clo.csv"),
        id_scheme: id_scheme.to_string(),
    };
    for f in [scans, &files.key, &files.roster, &files.clo] {
        if !f.exists() {
            return Err(StartError {
                text: format!("{}: not found", f.display()),
                console: "; --new-exam takes a folder of scans with key.csv, roster.csv and \
                          clo.csv beside it",
            });
        }
    }
    Ok(files)
}

/// Opens a native file dialog, parented to the main window, and answers on the UI thread when
/// it closes. The dialog runs on a thread of its own (on Windows and through the desktop
/// portal), so the window keeps painting meanwhile.
fn picker(ui: &AppWindow) -> Pick {
    let weak = ui.as_weak();
    Rc::new(move |req: PickRequest, done| {
        let kind = req.kind;
        let mut d = rfd::AsyncFileDialog::new().set_title(req.title.as_str());
        if let Some(start) = req.start.as_deref().filter(|s| s.is_dir()) {
            d = d.set_directory(start);
        }
        for (name, extensions) in &req.filters {
            d = d.add_filter(name.as_str(), extensions);
        }
        if let Some(ui) = weak.upgrade() {
            d = d.set_parent(&ui.window().window_handle());
        }
        let dialog = async move {
            let picked = match kind {
                PickKind::File => d.pick_file().await.map(|f| vec![f]),
                PickKind::Files => d.pick_files().await,
                PickKind::Folder => d.pick_folder().await.map(|f| vec![f]),
            };
            done(picked.map(|v| v.into_iter().map(|f| f.path().to_path_buf()).collect()));
        };
        // without an event loop there is no dialog: the answer is dropped unanswered, which the
        // shell takes as nothing picked
        let _ = slint::spawn_local(dialog);
    })
}

/// The program that shows a folder in the file manager on `platform`. Where the system keeps
/// it in a fixed place it is named by its full path, never looked up on PATH, which differs
/// with how the app was started (a start from Finder or the Dock has a minimal one): Explorer
/// in `system_root` (the Windows folder, `SystemRoot`) on Windows, `/usr/bin/open` on macOS;
/// elsewhere `xdg-open`, wherever PATH finds it.
fn file_manager(platform: Platform, system_root: Option<OsString>) -> Result<PathBuf, String> {
    Ok(match platform {
        Platform::Windows => {
            let root = system_root
                .filter(|r| !r.is_empty())
                .ok_or("cannot find Windows Explorer (SystemRoot is not set)")?;
            PathBuf::from(root).join("explorer.exe")
        }
        Platform::MacOs => PathBuf::from("/usr/bin/open"),
        Platform::Linux => PathBuf::from("xdg-open"),
    })
}

/// A program this window started and waits for: the file manager showing a folder, or the
/// demo.
trait Process: Send {
    /// Waits for its end.
    fn wait(&mut self);
    /// Whether it has ended, without waiting: an end seen here is taken back from the system,
    /// so no finished process is left behind.
    fn ended(&mut self) -> bool;
}

impl Process for std::process::Child {
    fn wait(&mut self) {
        // its exit code says nothing (Explorer's is 1 even when it worked)
        let _ = std::process::Child::wait(self);
    }

    fn ended(&mut self) -> bool {
        // a process the system can tell nothing of is not asked again
        !matches!(self.try_wait(), Ok(None))
    }
}

/// What this window started that no thread waits for, as none could start: each program
/// (whether it is the demo) is asked at the next start of the file manager or of the demo
/// whether it has ended, and forgotten once it has.
#[derive(Default)]
struct Kept(RefCell<Vec<(bool, Box<dyn Process>)>>);

impl Kept {
    /// Keeps `p`, the demo when `demo`.
    fn keep(&self, demo: bool, p: Box<dyn Process>) {
        self.0.borrow_mut().push((demo, p));
    }

    /// Forgets the programs that have ended; whether the demo still runs.
    fn reap(&self) -> bool {
        let mut kept = self.0.borrow_mut();
        kept.retain_mut(|(_, p)| !p.ended());
        kept.iter().any(|(demo, _)| *demo)
    }
}

/// Has `apart` wait for the end of `p` on a thread of its own, then run `ended`: `p` given back
/// when no thread could start, so it is not lost with the wait that never ran.
fn wait_apart<P: Process + 'static>(
    p: P,
    ended: impl FnOnce() + Send + 'static,
    apart: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
) -> Option<P> {
    let slot = Arc::new(std::sync::Mutex::new(Some(p)));
    let waited = Arc::clone(&slot);
    let started = apart(Box::new(move || {
        let taken = waited.lock().ok().and_then(|mut p| p.take());
        if let Some(mut p) = taken {
            p.wait();
        }
        ended();
    }));
    started.err().and_then(|_| slot.lock().ok()?.take())
}

/// Shows `dir`, an existing folder, in the system's file manager. Never a file: the file
/// manager would open it, or run it. `kept` keeps a file manager no thread waits for
/// ([`Kept`]).
fn reveal(dir: &Path, kept: &Kept) -> Result<(), String> {
    let program = file_manager(Platform::current(), std::env::var_os("SystemRoot"));
    show_with(
        dir,
        |dir| start_file_manager(program, dir),
        reveal_apart,
        kept,
    )
}

/// Shows `dir`, when it is a folder, with the file manager `start` starts on it: why not in the
/// system's words without their number, and without the folder, which the window names. Once
/// the file manager has started, the folder is shown: `apart` waits for its end on a thread of
/// its own, so no finished process is left behind, and when no thread can start, `kept` keeps
/// it ([`Kept`]). What `kept` holds is asked first whether it has ended.
fn show_with<P: Process + 'static>(
    dir: &Path,
    start: impl FnOnce(&Path) -> Result<P, String>,
    apart: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    kept: &Kept,
) -> Result<(), String> {
    kept.reap();
    if !dir.is_dir() {
        return Err("it does not exist".into());
    }
    let words = |e: std::io::Error| shell_slint::app_backend::system_words(&e.to_string());
    let dir = std::path::absolute(dir).map_err(words)?;
    if let Some(shown) = wait_apart(start(&dir)?, || {}, apart) {
        kept.keep(false, Box::new(shown));
    }
    Ok(())
}

/// Starts `program`, the file manager ([`file_manager`]), on `dir`: why not in the system's
/// words without their number, and without the folder, which the window names.
fn start_file_manager(
    program: Result<PathBuf, String>,
    dir: &Path,
) -> Result<std::process::Child, String> {
    let words = |e: std::io::Error| shell_slint::app_backend::system_words(&e.to_string());
    std::process::Command::new(program?)
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot open the file manager ({})", words(e)))
}

/// Runs `work` on a thread of its own, the one that waits for the file manager.
fn reveal_apart(work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("omr-reveal".into())
        .spawn(work)
        .map(|_| ())
}

/// Starts Mizan again on the invented demo data (`--demo`), in a window of its own; this window
/// and its exams folder stay as they are.
fn open_demo() -> Result<std::process::Child, String> {
    let words = |e: std::io::Error| shell_slint::app_backend::system_words(&e.to_string());
    let me = std::env::current_exe()
        .map_err(|e| format!("cannot find Mizan's program ({})", words(e)))?;
    start_demo(&me)
}

/// Starts `program` on the demo data, in a window of its own: why not, in the system's words,
/// when it cannot start.
fn start_demo(program: &Path) -> Result<std::process::Child, String> {
    let words = |e: std::io::Error| shell_slint::app_backend::system_words(&e.to_string());
    std::process::Command::new(program)
        .arg("--demo")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start Mizan again ({})", words(e)))
}

/// The demo started from this window, one at a time: open from its start until the thread that
/// waits for it sees it end, or, when no thread could wait for it, until a later start sees it
/// has ended ([`Kept`]).
#[derive(Default)]
struct OneDemo(Arc<AtomicBool>);

impl OneDemo {
    /// Starts the demo with `start`, unless the demo started here before is still open; `apart`
    /// waits for its end on a thread of its own, so no finished process is left behind. When no
    /// thread can start, `kept` keeps the demo, open while it runs ([`Kept`]). What `kept` holds
    /// is asked first whether it has ended. Why not, when the demo did not start.
    fn open<P: Process + 'static>(
        &self,
        start: impl FnOnce() -> Result<P, String>,
        apart: impl FnOnce(Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
        kept: &Kept,
    ) -> Result<DemoStart, String> {
        if kept.reap() || self.0.load(Ordering::SeqCst) {
            return Ok(DemoStart::AlreadyOpen);
        }
        let demo = start()?;
        self.0.store(true, Ordering::SeqCst);
        let open = Arc::clone(&self.0);
        let ended = move || open.store(false, Ordering::SeqCst);
        if let Some(demo) = wait_apart(demo, ended, apart) {
            // the demo runs, but no thread would see it end: a later start asks it
            self.0.store(false, Ordering::SeqCst);
            kept.keep(true, Box::new(demo));
        }
        Ok(DemoStart::Opened)
    }
}

/// Runs `work` on a thread of its own, the one that waits for the demo.
fn apart(work: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("omr-demo".into())
        .spawn(work)
        .map(|_| ())
}

/// What the window may ask of the operating system: file dialogs, the file manager, the demo in
/// a window of its own (one at a time), and saving the preferences.
fn host(ui: &AppWindow, prefs: Prefs) -> Host {
    let demo = OneDemo::default();
    // what no thread waits for, asked at the next start of the file manager or of the demo
    let kept = Rc::new(Kept::default());
    let shown = Rc::clone(&kept);
    Host {
        pick: Some(picker(ui)),
        reveal: Some(Rc::new(move |dir: &Path| reveal(dir, &shown))),
        save_prefs: Some(Rc::new(save_prefs)),
        demo: Some(Rc::new(move || demo.open(open_demo, apart, &kept))),
        prefs,
    }
}

/// How long the closed window waits for a background run that is still going to end.
const WIND_DOWN: std::time::Duration = std::time::Duration::from_secs(300);

/// The window of [`run_windowed`], bound to `backend` and set up, before it runs. It opens
/// maximized, so it fits the screen's work area whatever the screen's size and scale (at its
/// preferred 1440 × 900 its foot, the status bar, would lie under the taskbar or off a small
/// laptop's screen), and a shortcut set to run Mizan maximized is followed.
fn open_window(
    theme: Option<bool>,
    backend: Rc<RefCell<dyn Backend>>,
    live: bool,
    prefs: Prefs,
    unsaved: Option<String>,
) -> Result<(AppWindow, Rc<Shell>), slint::PlatformError> {
    let ui = AppWindow::new()?;
    // the Wayland app id and X11 class, matched by packaging/linux/mizan.desktop (its icon)
    let _ = slint::set_xdg_app_id("mizan");
    let shell = Shell::bind(&ui, backend);
    // the saved preferences apply first (the theme among them), the flags after
    shell.set_host(host(&ui, prefs));
    if let Some(why) = unsaved {
        shell.prefs_not_saved(&why);
    }
    if let Some(dark) = theme {
        ui.global::<Theme>().set_dark(dark);
    }
    if live {
        shell.navigate(Page::Scan);
    }
    shell.start_live_updates();
    // set before the window is shown: it is made maximized, and given its preferred size as
    // its own. A window given none is sized to it as it is shown, after it was maximized, and
    // on Windows stays maximized at that size, in the screen's corner
    ui.window().set_size(slint::LogicalSize::new(1440.0, 900.0));
    ui.window().set_maximized(true);
    Ok((ui, shell))
}

/// Runs the window until it is closed; then a run still going is ended (cancelled, or saved
/// whole) and every exam open is saved and closed (each writes its signed checkpoint), and what
/// could not be is said ([`close_report`]). `theme` is `--theme` (dark when true), which wins
/// over the theme saved in Settings.
fn run_windowed(
    theme: Option<bool>,
    backend: Rc<RefCell<dyn Backend>>,
    live: bool,
    prefs: Prefs,
    unsaved: Option<String>,
) -> Result<(), slint::PlatformError> {
    let (ui, shell) = open_window(theme, backend.clone(), live, prefs, unsaved)?;
    let ran = ui.run();
    // the window waits for a run to stop before it closes; should the event loop end anyway
    // (the system logs out), the run still ends here, cancelled or saved whole
    let stopped = shell_slint::backend::wind_down(&backend, WIND_DOWN);
    if !stopped {
        eprintln!("omr-desktop: a background run did not stop in time");
    }
    let unclosed = backend.borrow_mut().close_all();
    for u in &unclosed {
        eprintln!("{}", unclosed_console(u));
    }
    // the window goes first, and its timers with it: nothing of it runs while Mizan says so
    drop((shell, ui));
    if let Some((heading, text)) = close_report(!stopped, &unclosed) {
        tell(heading, &text, "");
    }
    ran
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operator_precedence() {
        let name = |flag: Option<&str>,
                    saved: Option<&str>,
                    user: Option<&str>,
                    username: Option<&str>| {
            operator_principal(flag, saved, user.map(Into::into), username.map(Into::into))
        };
        let all = (
            Some("Flag Name"),
            Some("Saved Name"),
            Some("user"),
            Some("username"),
        );
        assert_eq!(
            name(all.0, all.1, all.2, all.3).unwrap(),
            "principal:Flag Name"
        );
        assert_eq!(
            name(Some("principal:a11-instructor"), None, None, None).unwrap(),
            "principal:a11-instructor",
            "a principal is taken as its name"
        );
        assert_eq!(
            name(None, all.1, all.2, all.3).unwrap(),
            "principal:Saved Name"
        );
        assert_eq!(name(None, None, all.2, all.3).unwrap(), "principal:user");
        assert_eq!(name(None, None, None, all.3).unwrap(), "principal:username");
        assert_eq!(name(None, None, None, None).unwrap(), "principal:operator");
        // a saved or system name that is no valid name is passed over; a bad flag is refused
        assert_eq!(
            name(None, Some("bad: name"), Some(""), all.3).unwrap(),
            "principal:username"
        );
        let e = name(Some("a:b"), all.1, all.2, all.3).unwrap_err();
        assert!(
            !e.contains("--operator") && !e.contains("input:") && e.contains("colon"),
            "{e}"
        );
    }

    /// Started without a command line (a double-click), Mizan says why it cannot keep the
    /// exams in plain words: no flag in the window.
    #[test]
    fn the_exams_folder_refusals_name_no_flag() {
        let dir = tempfile::tempdir().expect("temp dir");
        // a home "folder" that is a file: the exams folder cannot be made in it
        let file = dir.path().join("home");
        std::fs::write(&file, b"").expect("write");
        let refusals = [
            exams_folder_in(None).unwrap_err(),
            exams_folder_in(Some("".into())).unwrap_err(),
            exams_folder_in(Some(file.into_os_string())).unwrap_err(),
        ];
        for e in &refusals {
            assert_eq!(shell_slint::words::technical(e), None, "{e}");
            assert!(!e.contains("os error"), "{e}");
        }
        assert!(refusals[0].contains("no home folder"), "{}", refusals[0]);
        assert!(
            refusals[2].contains("Mizan keeps your exams"),
            "{}",
            refusals[2]
        );
        let made = exams_folder_in(Some(dir.path().into())).expect("made");
        assert!(made.ends_with("OMR Exams") && made.is_dir());
    }

    /// A start refused for another reason than the exams folder (a mistyped --operator, with
    /// no exams folder given) adds no hint about the exams folder flag: that hint goes with the
    /// exams folder's own refusals. The name refused is said in words, its flag on the console
    /// only.
    #[test]
    fn only_the_exams_folder_refusals_hint_at_its_flag() {
        let a = parse(
            ["--operator", "a:b"].map(String::from).into_iter(),
            Platform::current(),
        )
        .expect("parsed");
        assert!(matches!(a.source, Source::Default));
        let Err(e) = backend(&a, &mut Prefs::default()) else {
            panic!("a mistyped operator is refused");
        };
        assert!(
            !e.text.contains("--operator") && e.text.contains("colon"),
            "{}",
            e.text
        );
        assert_eq!(shell_slint::words::technical(&e.text), None, "{}", e.text);
        assert!(
            e.console.contains("--operator") && !e.console.contains("--workspace"),
            "{}",
            e.console
        );
    }

    /// The folder `--grade` grades into, when it cannot be made, is named with why in the
    /// system's words without their number; what the option takes (`--out`) is said on the
    /// console only.
    #[test]
    fn a_grading_folder_that_cannot_be_made_names_its_flag_on_the_console_only() {
        let out: PathBuf = ["graded", "cs213-quiz-1"].iter().collect();
        let denied = std::io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 });
        let e = out_refused(&out, denied);
        let why = e
            .text
            .strip_prefix(&format!("{}: ", out.display()))
            .unwrap_or_else(|| panic!("the folder first: {}", e.text));
        assert!(
            !why.is_empty() && !why.contains("(os error") && !why.ends_with('.'),
            "{}",
            e.text
        );
        assert!(!e.text.contains("--out"), "{}", e.text);
        assert_eq!(shell_slint::words::technical(&e.text), None, "{}", e.text);
        assert!(e.console.contains("--out"), "{}", e.console);
    }

    /// A folder of Remark's workbooks copied by a Mac holds a `._` companion beside each
    /// workbook, ending in `.xlsx` too: only the workbooks are listed.
    #[test]
    fn a_folder_of_workbooks_leaves_out_the_companions_a_mac_writes() {
        let dir = tempfile::tempdir().expect("temp dir");
        for name in [
            "section-1.xlsx",
            "._section-1.xlsx",
            "section-2.XLSX",
            "._section-2.XLSX",
            "notes.txt",
        ] {
            std::fs::write(dir.path().join(name), b"PK").expect("write");
        }
        assert_eq!(
            workbooks(&[dir.path().to_path_buf()]).expect("listed"),
            [
                dir.path().join("section-1.xlsx"),
                dir.path().join("section-2.XLSX")
            ]
        );
    }

    /// Started from Finder, the Dock or Launchpad, a Mac app can be given a process serial
    /// number (`-psn_0_…`, notably at its first start after the prompt about an app downloaded
    /// from the internet): Mizan starts as if it had been given nothing, wherever the number
    /// stands. On Windows and Linux it is an unknown argument, as any other is on a Mac.
    #[test]
    fn a_mac_passes_over_the_process_serial_number_it_adds() {
        let args = |a: &[&str]| {
            a.iter()
                .map(|&s| String::from(s))
                .collect::<Vec<_>>()
                .into_iter()
        };
        let a = parse(args(&["-psn_0_1234567"]), Platform::MacOs).expect("started");
        assert!(matches!(a.source, Source::Default) && a.screenshot.is_none());
        let a = parse(args(&["-psn_0_1", "--demo"]), Platform::MacOs).expect("started");
        assert!(matches!(a.source, Source::Demo));
        let a = parse(args(&["--grade", "scans", "-psn_0_1"]), Platform::MacOs).expect("parsed");
        let Source::Grade(g) = a.source else {
            panic!("--grade grades");
        };
        assert_eq!(g.inputs, [PathBuf::from("scans")]);
        for (arg, platform) in [
            ("-psn_0_1234567", Platform::Windows),
            ("-psn_0_1234567", Platform::Linux),
            ("-x", Platform::MacOs),
        ] {
            let Err(e) = parse(args(&[arg]), platform) else {
                panic!("{platform:?}: {arg} is refused");
            };
            assert!(e.starts_with("unknown argument"), "{platform:?}: {e}");
        }
    }

    /// `--version` (or `-V`) says which build this is, as `omr --version` does, and starts
    /// nothing: no exam is opened and no window either.
    #[test]
    fn version_says_which_build_this_is_and_starts_nothing() {
        for given in [&["--version"][..], &["-V"], &["--demo", "--version"]] {
            let a = parse(given.iter().map(|&s| String::from(s)), Platform::current())
                .unwrap_or_else(|e| panic!("{given:?}: {e}"));
            assert!(a.version, "{given:?}");
        }
        assert_eq!(
            version_line(),
            format!("omr-desktop {}", omr_app::build::current().version_text())
        );
        assert!(USAGE.contains("-V, --version"), "{USAGE}");
        // the run says the line and ends there: anything started after it would refuse the
        // name given (it holds a colon) and say that Mizan cannot start
        let told = RefCell::new(Vec::new());
        let code = run(
            ["--operator", "a:b", "--version"]
                .map(String::from)
                .into_iter(),
            |heading: &str, text: &str, _: &str| {
                told.borrow_mut()
                    .push((heading.to_string(), text.to_string()));
            },
        );
        assert_eq!(
            *told.borrow(),
            [("Mizan".to_string(), version_line())],
            "said once, and only the line"
        );
        assert_eq!(code, ExitCode::SUCCESS);
    }

    /// A Mac release build started from Finder, the Dock or Launchpad prints to no one (its
    /// stderr is no terminal): it says why it cannot start in a window, as the Windows release
    /// build does. Started from a terminal, it prints there only, with no window that repeats
    /// the text and keeps the terminal waiting. The Windows release build, a GUI program, always
    /// shows the window; debug builds, run from a terminal, print it only. (Linux:
    /// `a_linux_release_build_started_from_the_menu_says_why_in_a_window`.)
    #[test]
    fn a_mac_release_build_says_why_it_cannot_start_in_a_window() {
        use Platform::{MacOs, Windows};
        // platform, release build, stderr a terminal: shown in a window
        for (platform, release, terminal, window) in [
            (MacOs, true, false, true),
            (MacOs, true, true, false),
            (Windows, true, false, true),
            (Windows, true, true, true),
            (MacOs, false, false, false),
            (MacOs, false, true, false),
            (Windows, false, false, false),
            (Windows, false, true, false),
        ] {
            // DISPLAY and WAYLAND_DISPLAY are Linux's: they change nothing here
            for display in [true, false] {
                assert_eq!(
                    tells_in_a_window(platform, release, terminal, display),
                    window,
                    "{platform:?}, release {release}, stderr a terminal {terminal}"
                );
            }
        }
    }

    /// A fault in the program (a panic on the thread that runs the window) ends Mizan with a
    /// window that says it stopped, in plain words, and a failure exit; nothing about it is
    /// written into Mizan's own data folder. A run that ends as it should says nothing more.
    #[test]
    fn a_fault_says_that_mizan_stopped_and_fails() {
        let files = || -> Vec<PathBuf> {
            let listed = omr_app::keys::key_dir().and_then(|d| std::fs::read_dir(d).ok());
            let mut files: Vec<PathBuf> = listed
                .map(|r| r.filter_map(Result::ok).map(|e| e.path()).collect())
                .unwrap_or_default();
            files.sort();
            files
        };
        let before = files();
        let told = RefCell::new(Vec::new());
        let tell = |heading: &str, text: &str| {
            told.borrow_mut()
                .push((heading.to_string(), text.to_string()));
        };
        let code = guarded(|| panic!("a fault in the program"), tell);
        assert_eq!(code, ExitCode::FAILURE);
        assert_eq!(
            *told.borrow(),
            [(
                "Mizan stopped".to_string(),
                "Mizan stopped because of a fault in the program. Start it again and open the \
                 exam to see what was saved."
                    .to_string()
            )]
        );
        for (heading, text) in told.borrow().iter() {
            assert_eq!(shell_slint::words::technical(heading), None, "{heading}");
            assert_eq!(shell_slint::words::technical(text), None, "{text}");
        }
        assert_eq!(files(), before, "no note of the fault");

        let told = RefCell::new(Vec::<String>::new());
        let code = guarded(
            || ExitCode::from(2),
            |heading, _| told.borrow_mut().push(heading.to_string()),
        );
        assert_eq!(code, ExitCode::from(2));
        assert!(told.borrow().is_empty(), "{:?}", told.borrow());
    }

    /// Once the window has closed, a background run that did not stop in time or an exam that
    /// could not be saved and closed is said, in plain words, with what to do; when everything
    /// was saved nothing is.
    #[test]
    fn a_close_that_could_not_save_everything_says_so() {
        assert_eq!(close_report(false, &[]), None);
        let unclosed = [Unclosed {
            line: "CS 211 Midterm 1: the disk is full".to_string(),
            saved: false,
        }];
        for (timed_out, unclosed) in [
            (true, &[][..]),
            (false, &unclosed[..]),
            (true, &unclosed[..]),
        ] {
            let (heading, text) = close_report(timed_out, unclosed)
                .unwrap_or_else(|| panic!("said: {timed_out}, {unclosed:?}"));
            assert_eq!(heading, "Mizan could not finish saving");
            assert!(
                text.ends_with("Open the exam again and check its last decisions."),
                "{text}"
            );
            assert_eq!(
                text.contains("CS 211 Midterm 1: the disk is full"),
                !unclosed.is_empty(),
                "{text}"
            );
            assert_eq!(
                text.contains("A background run did not stop in time."),
                timed_out && !unclosed.is_empty(),
                "{text}"
            );
            for s in [heading, text.as_str()] {
                assert_eq!(shell_slint::words::technical(s), None, "{s}");
            }
        }
        assert_eq!(
            close_report(true, &[]).map(|(_, text)| text).as_deref(),
            Some("Open the exam again and check its last decisions.")
        );
    }

    /// The message once the window has closed says why each exam could not be saved and
    /// closed, as the window says it when another folder opens: one of the exam's files, never
    /// the files Mizan keeps in the exam's folder, in the system's words without their number,
    /// then what to do. An exam that was saved, though this computer's copy of its checkpoint
    /// could not be kept (or read back), is said apart, with that folder of Mizan's own data:
    /// nothing in it needs checking.
    #[test]
    fn the_exit_message_says_why_each_exam_was_not_saved() {
        use shell_slint::app_backend::unclosed_exam;
        use shell_slint::backend::ExamId;
        let denied = || std::io::Error::from_raw_os_error(if cfg!(windows) { 5 } else { 13 });
        let copy: PathBuf = [
            "exams",
            "cs213-quiz-1",
            "project.omrproj",
            "cache",
            "pages.json.tmp",
        ]
        .iter()
        .collect();
        let quiz = unclosed_exam(
            &ExamId("cs213-quiz-1".into()),
            &omr_app::export::io_at(&copy, denied()),
        );
        let checkpoints: PathBuf = ["omr", "checkpoints"].iter().collect();
        let checkpoint = |lead: &str| {
            unclosed_exam(
                &ExamId("cs211-mt1".into()),
                &omr_app::AppError::Store(format!(
                    "{lead}{}: Mizan is not allowed to use it; make the folder writable by this \
                     user only, or set OMR_KEY_DIR to a private local folder (not a sync or \
                     network folder)",
                    checkpoints
                        .join("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.json")
                        .display()
                )),
            )
        };
        let not_kept = checkpoint("cannot keep the checkpoint in ");
        let not_read = checkpoint("cannot read the checkpoint in ");
        let plain = |text: &str| {
            for never in [
                "project.omrproj",
                "pages.json",
                "os error",
                "OMR_KEY_DIR",
                "cannot keep the checkpoint",
                "cannot read the checkpoint",
            ] {
                assert!(!text.contains(never), "{never}: {text}");
            }
            assert_eq!(shell_slint::words::technical(text), None, "{text}");
        };
        let (_, text) = close_report(false, std::slice::from_ref(&quiz)).expect("said");
        assert!(
            text.contains("cs213-quiz-1: one of the exam's files could not be read or saved ("),
            "{text}"
        );
        assert!(
            text.ends_with("Open the exam again and check its last decisions."),
            "{text}"
        );
        plain(&text);
        for saved in [&not_kept, &not_read] {
            let (_, text) = close_report(false, std::slice::from_ref(saved)).expect("said");
            assert!(
                text.starts_with(
                    "Saved, but this computer's copy of the exam's checkpoint was not kept:\n\
                     cs211-mt1: Mizan's own data folder could not be used to "
                ),
                "{text}"
            );
            assert!(text.contains(&checkpoints.display().to_string()), "{text}");
            assert!(!text.contains("check its last decisions"), "{text}");
            plain(&text);
        }
        let (heading, text) = close_report(false, &[quiz.clone(), not_kept]).expect("said");
        assert_eq!(heading, "Mizan could not finish saving");
        assert!(
            text.contains("cs213-quiz-1: one of the exam's files")
                && text.contains("cs211-mt1: Mizan's own data folder"),
            "{text}"
        );
        assert!(
            text.ends_with("Open the exam again and check its last decisions."),
            "{text}"
        );
        plain(&text);
        let other = unclosed_exam(
            &ExamId("cs212-quiz-2".into()),
            &omr_app::export::io_at(&copy, denied()),
        );
        let (_, text) = close_report(false, &[quiz, other]).expect("said");
        assert!(
            text.ends_with("Open each exam again and check its last decisions."),
            "{text}"
        );
        plain(&text);
    }

    /// The console names each exam that could not be saved and closed under the heading the exit
    /// message gives it: an exam that was saved, only this computer's copy of its checkpoint not
    /// kept, is never said not to be saved. A folder in Arabic is printed without the direction
    /// marks the window gives it.
    #[test]
    fn the_console_says_an_exam_saved_without_its_checkpoint_as_saved() {
        use shell_slint::app_backend::unclosed_exam;
        use shell_slint::backend::ExamId;
        let checkpoints: PathBuf = ["بيانات", "checkpoints"].iter().collect();
        let saved = unclosed_exam(
            &ExamId("cs211-mt1".into()),
            &omr_app::AppError::Store(format!(
                "cannot keep the checkpoint in {}: Mizan is not allowed to use it; make the folder \
                 writable by this user only, or set OMR_KEY_DIR to a private local folder (not a \
                 sync or network folder)",
                checkpoints
                    .join("0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a5b.json")
                    .display()
            )),
        );
        let said = unclosed_console(&saved);
        assert!(
            said.starts_with(
                "omr-desktop: saved, but this computer's copy of the exam's checkpoint was not \
                 kept: cs211-mt1: Mizan's own data folder could not be used to keep the exam's \
                 checkpoint in "
            ),
            "{said}"
        );
        assert!(!said.contains("not saved"), "{said}");
        assert!(said.contains(&checkpoints.display().to_string()), "{said}");
        assert_eq!(shell_slint::bidi::plain(&said), said);
        let unsaved = unclosed_exam(
            &ExamId("cs213-quiz-1".into()),
            &omr_app::AppError::Io(std::io::Error::other("No space left on device")),
        );
        assert_eq!(
            unclosed_console(&unsaved),
            "omr-desktop: not saved and closed properly: cs213-quiz-1: No space left on device"
        );
    }

    /// When no window of Mizan can run, as after a fault whose panic took the toolkit's event
    /// loop with it, the system's own message box says what the window would have said.
    #[test]
    fn the_system_box_says_it_when_no_window_can_run() {
        // the toolkit opens windows here but has no event loop to run them
        i_slint_backend_testing::init_no_event_loop();
        let told = RefCell::new(Vec::new());
        show_in_a_window("Mizan stopped", "Start it again.", |heading, text| {
            told.borrow_mut()
                .push((heading.to_string(), text.to_string()));
        });
        assert_eq!(
            *told.borrow(),
            [("Mizan stopped".to_string(), "Start it again.".to_string())]
        );
    }

    /// A background run whose worker thread stops on a fault (a panic) takes its reports with
    /// it: the run ends as one that stopped without a result, said in plain words with what to
    /// do. No worker catches its own faults for this.
    #[test]
    fn a_worker_that_stops_on_a_fault_ends_its_run_in_plain_words() {
        let mut inputs = define::Inputs::new(define::Sheet::Template("iau-ccsit-v1".into()), 20);
        inputs.infer_key = true;
        let (def, _) = define::define(&inputs).expect("an exam");
        let (tx, rx) = std::sync::mpsc::channel::<JobEvent>();
        let worker = std::thread::Builder::new()
            .name("omr-grade".into())
            .spawn(move || {
                let _reports = tx;
                panic!("a fault in the run");
            })
            .expect("a worker");
        assert!(worker.join().is_err(), "the worker stopped on its fault");
        let mut app =
            AppBackend::grading(&def, rx, omr_app::Cancel::default(), None, "principal:a11");
        app.pump();
        assert!(!app.grading_in_progress(), "the run has ended");
        let e = app.grading_error().expect("without a result");
        assert!(
            e.starts_with("The background run stopped without a result") && e.contains("(F5)"),
            "{e}"
        );
        assert_eq!(shell_slint::words::technical(&e), None, "{e}");
    }

    /// A thread of the program that cannot start (here as when the system has no room for
    /// another) says why in the system's words without their number, which the window says
    /// after "Cannot start the grading worker".
    #[test]
    fn a_thread_that_cannot_start_says_why_in_the_systems_words() {
        let e = unstarted(std::io::Error::from_raw_os_error(11));
        assert!(
            !e.is_empty() && !e.contains("(os error") && !e.ends_with('.'),
            "{e}"
        );
        assert_eq!(shell_slint::words::technical(&e), None, "{e}");
    }

    /// A save of the preferences that fails is not dropped: it says why, in the system's words
    /// without its error number, for the window to say. A save that works reads back as it was.
    #[test]
    fn a_settings_save_that_fails_says_why() {
        let dir = tempfile::tempdir().expect("temp dir");
        let p = Prefs {
            operator: Some("Huda A".into()),
            ..Prefs::default()
        };
        let file = dir.path().join("omr").join("desktop.json");
        assert_eq!(save_prefs_to(Some(file.clone()), &p), Ok(()));
        let saved = std::fs::read(&file).expect("saved");
        assert_eq!(Prefs::from_json(&saved), p);
        // a file where the data folder should be: no folder, so no save
        let blocked = dir.path().join("blocked");
        std::fs::write(&blocked, b"").expect("write");
        let e = save_prefs_to(Some(blocked.join("desktop.json")), &p)
            .expect_err("no folder to save into");
        assert!(
            !e.is_empty() && !e.contains("os error") && !e.ends_with('.'),
            "{e}"
        );
        assert_eq!(shell_slint::words::technical(&e), None, "{e}");
        let e = save_prefs_to(None, &p).expect_err("no data folder");
        assert_eq!(e, "this account has no folder for Mizan's own data");
    }

    /// The file manager is named by its full path where the system keeps it in a fixed place,
    /// so PATH (a minimal one when Finder or the Dock started the app) never decides what runs.
    #[test]
    fn the_file_manager_is_named_by_its_full_path() {
        assert_eq!(
            file_manager(Platform::MacOs, None),
            Ok(PathBuf::from("/usr/bin/open"))
        );
        let root = OsString::from(r"C:\Windows");
        assert_eq!(
            file_manager(Platform::Windows, Some(root.clone())),
            Ok(PathBuf::from(&root).join("explorer.exe"))
        );
        for unset in [None, Some(OsString::new())] {
            let e = file_manager(Platform::Windows, unset).unwrap_err();
            assert!(e.contains("Windows Explorer"), "{e}");
        }
        assert_eq!(
            file_manager(Platform::Linux, None),
            Ok(PathBuf::from("xdg-open"))
        );
    }

    /// Why a folder cannot be shown leaves the folder out (the window names it, once) and gives
    /// the system's words without their number: a folder that is not there, and a file manager
    /// that cannot be started (none is there, so nothing starts).
    #[test]
    fn a_folder_that_cannot_be_shown_says_why_without_naming_it() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let program = || Ok(tmp.path().join("file-manager"));
        let start = |dir: &Path| start_file_manager(program(), dir);
        let kept = Kept::default();
        assert_eq!(
            show_with(&tmp.path().join("cs213-quiz-1"), start, reveal_apart, &kept),
            Err("it does not exist".to_string())
        );
        let e = show_with(tmp.path(), start, reveal_apart, &kept)
            .expect_err("no file manager to start");
        assert!(e.starts_with("cannot open the file manager ("), "{e}");
        let folder = tmp.path().display().to_string();
        assert!(!e.contains("os error") && !e.contains(&folder), "{e}");
        assert_eq!(shell_slint::words::technical(&e), None, "{e}");
        assert!(kept.0.borrow().is_empty(), "nothing started, nothing kept");
    }

    /// A Linux release build started from the applications menu says why it cannot start in a
    /// window, as the Windows and Mac release builds do: the menu entry starts it with no
    /// terminal (`Terminal=false`), so what it prints reaches no one. Started from a terminal,
    /// it prints there only; with no display to open a window in (neither DISPLAY nor
    /// WAYLAND_DISPLAY set, or set empty), it prints only; a debug build prints only.
    #[test]
    fn a_linux_release_build_started_from_the_menu_says_why_in_a_window() {
        // release build, stderr a terminal, a display: shown in a window
        for (release, terminal, display, window) in [
            (true, false, true, true),
            (true, true, true, false),
            (true, false, false, false),
            (true, true, false, false),
            (false, false, true, false),
            (false, true, true, false),
            (false, false, false, false),
            (false, true, false, false),
        ] {
            assert_eq!(
                tells_in_a_window(Platform::Linux, release, terminal, display),
                window,
                "release {release}, stderr a terminal {terminal}, a display {display}"
            );
        }
        let set = |v: &str| Some(OsString::from(v));
        // DISPLAY (X11), WAYLAND_DISPLAY: a display
        for (x11, wayland, display) in [
            (set(":0"), None, true),
            (None, set("wayland-0"), true),
            (set(":0"), set("wayland-0"), true),
            (None, None, false),
            (set(""), None, false),
            (set(""), set(""), false),
            (set(""), set("wayland-0"), true),
        ] {
            assert_eq!(
                has_display(x11.as_deref(), wayland.as_deref()),
                display,
                "DISPLAY {x11:?}, WAYLAND_DISPLAY {wayland:?}"
            );
        }
    }

    /// Why Mizan cannot start is printed without the direction marks its window gives a folder
    /// or an exam's name written in Arabic: they are for the window, and a console shows some
    /// of them as boxes. The rest is printed as the window says it, the console's words after.
    #[test]
    fn the_console_is_told_without_direction_marks() {
        let said = "Mizan may not write to \u{2066}…/\u{200E}مقررات/\u{200E}الاختبارات\u{2069}. \
                    Copy the exam's folder to a folder of your own, or ask for write access, \
                    then start Mizan";
        assert_eq!(
            console_line(said, "; or give another folder"),
            "Mizan may not write to …/مقررات/الاختبارات. Copy the exam's folder to a folder of \
             your own, or ask for write access, then start Mizan; or give another folder"
        );
        assert_eq!(console_line("Mizan cannot start", ""), "Mizan cannot start");
    }

    /// `--grade` prints its definition's warnings as a new exam's Scan log says them, after the
    /// program's name: the key file's as it is, never as the roster's; a roster's that names the
    /// student's line in the file as it is; any other after "roster: ".
    #[test]
    fn a_grading_runs_warnings_are_printed_as_the_scan_log_says_them() {
        let key = omr_app::exam::KeyFile {
            forms: Vec::new(),
            points: Default::default(),
            ignored_questions: vec![31],
        }
        .ignored_warning(30)
        .expect("the key file's warning");
        let line = warning_line(&key);
        assert_eq!(line, format!("omr-desktop: {key}"));
        assert!(!line.contains("roster"), "{line}");
        assert_eq!(
            warning_line("roster line 3: no name"),
            "omr-desktop: roster line 3: no name"
        );
        assert_eq!(
            warning_line("IDs of different lengths: 9 × 9 characters, 1 × 10 characters"),
            "omr-desktop: roster: IDs of different lengths: 9 × 9 characters, 1 × 10 characters"
        );
    }

    /// The window opens maximized: it then fits the screen's work area whatever the screen's
    /// size and scale, and a shortcut set to run Mizan maximized is followed. At its preferred
    /// 1440 × 900 its foot, the status bar, would lie under the taskbar or off the screen of a
    /// small laptop. It is given that size as its own: a window given none is sized to it as it
    /// is shown, after it was maximized, and on Windows stays maximized at that size.
    #[test]
    fn the_window_opens_maximized_to_fit_the_screen() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        // a window with no size but the one it is given (the testing backend's takes its
        // preferred size of itself, as one on a screen does when it is shown)
        struct Bare(Rc<MinimalSoftwareWindow>);
        impl Platform for Bare {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.0.clone())
            }
        }
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(Bare(window.clone()))).expect("the platform");
        let backend: Rc<RefCell<dyn Backend>> = Rc::new(RefCell::new(DemoBackend::new()));
        let (ui, _shell) =
            open_window(None, backend, false, Prefs::default(), None).expect("the window");
        assert!(ui.window().is_maximized());
        assert_eq!(window.size(), slint::PhysicalSize::new(1440, 900));
    }

    /// The script that adds Mizan to the applications menu, run from a folder whose name holds
    /// what sed and a desktop entry each take for their own (&, %, $ and a space): the entry
    /// starts omr-desktop in that folder, its path written with the desktop entry's escapes,
    /// with both icons in place. An option it does not know changes nothing; `--remove` takes
    /// the entry and both icons out of the menu again.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_menu_entry_starts_mizan_from_any_folder_and_can_be_removed() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let here = tmp.path().join("R&D 100% $HOME");
        std::fs::create_dir_all(&here).expect("folder");
        let linux = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/linux");
        for f in ["install-desktop-entry.sh", "mizan.desktop"] {
            std::fs::copy(linux.join(f), here.join(f)).expect("copy");
        }
        let icons = [(256, "a 256 px icon"), (512, "a 512 px icon")];
        for (size, bytes) in icons {
            std::fs::write(here.join(format!("mizan-{size}.png")), bytes).expect("icon");
        }
        let data = tmp.path().join("data");
        let entry = data.join("applications/mizan.desktop");
        let icon = |size| data.join(format!("icons/hicolor/{size}x{size}/apps/mizan.png"));
        let run = |args: &[&str]| {
            std::process::Command::new("sh")
                .arg(here.join("install-desktop-entry.sh"))
                .args(args)
                .env("XDG_DATA_HOME", &data)
                .output()
                .expect("sh runs the script")
        };
        let out = run(&[]);
        assert!(out.status.success(), "{out:?}");
        // in a quoted argument \ " ` $ take a backslash, and that backslash another (the value
        // is a string); % is written %%
        let path = here.join("omr-desktop");
        let mut quoted = String::new();
        for c in path.to_str().expect("a path in UTF-8").chars() {
            match c {
                '\\' => quoted.push_str(r"\\\\"),
                '"' | '`' | '$' => {
                    quoted.push_str(r"\\");
                    quoted.push(c);
                }
                '%' => quoted.push_str("%%"),
                c => quoted.push(c),
            }
        }
        let written = std::fs::read_to_string(&entry).expect("the menu entry");
        let packaged = std::fs::read_to_string(linux.join("mizan.desktop")).expect("packaged");
        let expected: Vec<String> = packaged
            .lines()
            .map(|l| {
                if l.starts_with("Exec=") {
                    format!("Exec=\"{quoted}\"")
                } else {
                    l.to_string()
                }
            })
            .collect();
        assert_eq!(written.lines().collect::<Vec<_>>(), expected);
        for (size, bytes) in icons {
            assert_eq!(
                std::fs::read_to_string(icon(size)).ok().as_deref(),
                Some(bytes)
            );
        }
        // an option it does not know: nothing is changed
        let out = run(&["--remvoe"]);
        assert!(!out.status.success(), "{out:?}");
        assert!(entry.exists() && icon(256).exists() && icon(512).exists());
        let out = run(&["--remove"]);
        assert!(out.status.success(), "{out:?}");
        assert!(!entry.exists() && !icon(256).exists() && !icon(512).exists());
    }

    /// A demo that cannot start says why in the system's words, without the system's number
    /// ("(os error 2)"): here the program to start again is not there.
    #[test]
    fn a_demo_that_cannot_start_says_why_in_the_systems_words() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let e = start_demo(&tmp.path().join("omr-desktop")).expect_err("no program to start");
        assert!(e.starts_with("cannot start Mizan again ("), "{e}");
        assert!(!e.contains("os error"), "{e}");
    }

    /// One demo at a time: a start while the demo started before is open starts nothing and
    /// says it is open; once that demo has ended, the next start opens another. A demo that
    /// could not start says why and holds back no later start. The thread that waits for a demo
    /// sees it end.
    #[test]
    fn one_demo_is_open_at_a_time() {
        let (one, kept) = (OneDemo::default(), Kept::default());
        let starts = std::cell::Cell::new(0);
        let start = || {
            starts.set(starts.get() + 1);
            Ok::<_, String>(Fake::default())
        };
        // the wait for the demo's end, kept here until the demo ends
        let waiting: RefCell<Option<Box<dyn FnOnce() + Send>>> = RefCell::new(None);
        let keep = |wait: Box<dyn FnOnce() + Send>| -> std::io::Result<()> {
            *waiting.borrow_mut() = Some(wait);
            Ok(())
        };
        let ends = || waiting.borrow_mut().take().expect("its end is waited for")();
        assert_eq!(one.open(start, keep, &kept), Ok(DemoStart::Opened));
        assert_eq!(one.open(start, keep, &kept), Ok(DemoStart::AlreadyOpen));
        assert_eq!(starts.get(), 1, "a start while it is open starts nothing");
        ends();
        assert_eq!(one.open(start, keep, &kept), Ok(DemoStart::Opened));
        assert_eq!(starts.get(), 2, "once it has ended, another");
        ends();
        let cannot = || Err::<Fake, _>("cannot start Mizan again (not found)".to_string());
        assert_eq!(
            one.open(cannot, keep, &kept),
            Err("cannot start Mizan again (not found)".to_string())
        );
        assert_eq!(one.open(start, keep, &kept), Ok(DemoStart::Opened));
        ends();
        // the program's own way: a thread of its own waits, and sees the demo end
        assert_eq!(one.open(start, apart, &kept), Ok(DemoStart::Opened));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while one.0.load(Ordering::SeqCst) {
            assert!(
                std::time::Instant::now() < deadline,
                "the demo's end is seen"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(one.open(start, keep, &kept), Ok(DemoStart::Opened));
    }

    /// A demo that started is open, though no thread could wait for its end: no failure is
    /// said ("could not be opened" while it runs). While it runs, a start starts nothing and
    /// says it is open.
    #[test]
    fn a_demo_that_started_is_open_though_no_thread_waits_for_it() {
        let (one, kept) = (OneDemo::default(), Kept::default());
        let starts = std::cell::Cell::new(0);
        let start = || {
            starts.set(starts.get() + 1);
            Ok::<_, String>(Fake::default())
        };
        assert_eq!(one.open(start, no_thread, &kept), Ok(DemoStart::Opened));
        assert_eq!(
            one.open(start, no_thread, &kept),
            Ok(DemoStart::AlreadyOpen)
        );
        assert_eq!(starts.get(), 1, "a start while it runs starts nothing");
    }

    /// A program a test starts: it runs until `end`, and says whether its end was taken back
    /// from the system (waited for, or seen to have ended), as a finished process must be.
    #[derive(Clone, Default)]
    struct Fake {
        ended: Arc<AtomicBool>,
        taken: Arc<AtomicBool>,
    }

    impl Fake {
        fn end(&self) {
            self.ended.store(true, Ordering::SeqCst);
        }

        fn taken(&self) -> bool {
            self.taken.load(Ordering::SeqCst)
        }
    }

    impl Process for Fake {
        fn wait(&mut self) {
            // it ends as it is waited for
            self.end();
            self.taken.store(true, Ordering::SeqCst);
        }

        fn ended(&mut self) -> bool {
            let ended = self.ended.load(Ordering::SeqCst);
            if ended {
                self.taken.store(true, Ordering::SeqCst);
            }
            ended
        }
    }

    /// A thread that cannot start, as when the system has no room for another.
    fn no_thread(_: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        Err(std::io::Error::other("no thread"))
    }

    /// The wait run at once, as a thread would run it: the program ends as it is waited for.
    fn at_once(wait: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        wait();
        Ok(())
    }

    /// A demo no thread could wait for is asked at the next start whether it has ended: once
    /// it has, its end is taken back from the system, so no finished process is left behind,
    /// and another demo opens.
    #[test]
    fn a_demo_no_thread_waits_for_is_taken_back_once_it_has_ended() {
        let (one, kept) = (OneDemo::default(), Kept::default());
        let demo = Fake::default();
        assert_eq!(
            one.open(|| Ok(demo.clone()), no_thread, &kept),
            Ok(DemoStart::Opened)
        );
        demo.end();
        let next = Fake::default();
        assert_eq!(
            one.open(|| Ok(next.clone()), at_once, &kept),
            Ok(DemoStart::Opened)
        );
        assert!(demo.taken(), "the demo that ended is taken back");
        assert!(
            next.taken() && kept.0.borrow().is_empty(),
            "nothing is left behind"
        );
    }

    /// Once the file manager has started, the folder is shown, though no thread could wait for
    /// its end: nothing is said to have failed. The file manager is kept, holding back no demo,
    /// and asked at the next start of the file manager or of the demo whether it has ended,
    /// its end taken back from the system then.
    #[test]
    fn a_folder_is_shown_though_no_thread_waits_for_the_file_manager() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let (one, kept) = (OneDemo::default(), Kept::default());
        let shown = Fake::default();
        assert_eq!(
            show_with(tmp.path(), |_| Ok(shown.clone()), no_thread, &kept),
            Ok(())
        );
        assert_eq!(kept.0.borrow().len(), 1, "the file manager is kept");
        assert_eq!(
            one.open(|| Ok(Fake::default()), at_once, &kept),
            Ok(DemoStart::Opened)
        );
        assert!(!shown.taken(), "it still runs");
        shown.end();
        assert_eq!(
            one.open(|| Ok(Fake::default()), at_once, &kept),
            Ok(DemoStart::Opened)
        );
        assert!(
            shown.taken() && kept.0.borrow().is_empty(),
            "taken back at the next demo"
        );
        let again = Fake::default();
        assert_eq!(
            show_with(tmp.path(), |_| Ok(again.clone()), no_thread, &kept),
            Ok(())
        );
        again.end();
        assert_eq!(
            show_with(tmp.path(), |_| Ok(Fake::default()), at_once, &kept),
            Ok(())
        );
        assert!(
            again.taken() && kept.0.borrow().is_empty(),
            "taken back at the next file manager"
        );
    }

    /// A screenshot run that cannot take its screenshots says why through `tell`, as a start
    /// that fails does: a Windows release build has no console, so a reason only printed would
    /// reach no one. Here the scans folder given for the New-exam card is not there: the window
    /// names it, and only the console says what the option takes.
    #[test]
    fn a_screenshot_run_that_fails_says_why() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let shots = tmp.path().join("shots");
        let scans = tmp.path().join("CS213 Quiz 1");
        let told = RefCell::new(Vec::new());
        let code = run(
            [
                "--screenshot".to_string(),
                shots.display().to_string(),
                "--new-exam".to_string(),
                scans.display().to_string(),
            ]
            .into_iter(),
            |heading: &str, text: &str, console: &str| {
                told.borrow_mut().push((
                    heading.to_string(),
                    text.to_string(),
                    console.to_string(),
                ));
            },
        );
        assert_eq!(code, ExitCode::FAILURE);
        let told = told.into_inner();
        let [(heading, text, console)] = &told[..] else {
            panic!("said once: {told:?}");
        };
        assert_eq!(heading, "Mizan could not take the screenshots");
        assert_eq!(text, &format!("{}: not found", scans.display()));
        assert!(
            console.contains("--new-exam takes a folder of scans"),
            "{console}"
        );
        assert!(!shots.exists(), "nothing rendered");
    }

    /// The lines of `markup` where a window declares a callback or function named after one of
    /// a window's own, `close` or `hide`: Slint lets the declaration shadow the window's, and
    /// says so in every build.
    fn shadowing(markup: &str) -> Vec<String> {
        let mut window = false;
        let mut found = Vec::new();
        for line in markup.lines() {
            if line.starts_with("component ") || line.starts_with("export component ") {
                window = line.contains(" inherits Window ");
            }
            let code = line.split("//").next().unwrap_or_default();
            let words: Vec<&str> = code
                .split(|c: char| !(c.is_alphanumeric() || c == '-'))
                .filter(|w| !w.is_empty())
                .collect();
            let shadows = words.windows(2).any(|w| {
                matches!(w[0], "callback" | "function") && matches!(w[1], "close" | "hide")
            });
            if window && shadows {
                found.push(line.trim().to_string());
            }
        }
        found
    }

    /// No window of the app declares a callback or function named after one of the window's
    /// own: the error window's Close button called a `close` of its own, which shadowed the
    /// window's, and every build warned of it.
    #[test]
    fn no_window_shadows_a_function_of_its_own() {
        assert_eq!(
            shadowing(include_str!("../ui/app.slint")),
            Vec::<String>::new()
        );
        let before = "export component ErrorWindow inherits Window {\n    callback close();\n}\n";
        assert_eq!(shadowing(before), ["callback close();"]);
        let card = "component Card inherits Rectangle {\n    callback close();\n}\n";
        assert!(shadowing(card).is_empty(), "a card has no close of its own");
    }
}
