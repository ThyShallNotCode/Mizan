//! `omr`: headless command-line front end (spec §4.3, §16.4).
//!
//! ```text
//! omr templates
//! omr sheet render --spec spec.json --out sheets.pdf [--copies N]
//! omr survey <scans…> [--template iau-ccsit-v1 | --spec spec.json] [--key key.csv]
//!            [--key-sheet FILE …] [--roster FILE] [--answer A …] [--json]
//!                                      (exit 2 while the proposal asks a question)
//! omr grade <inputs…> --template iau-ccsit-v1 | --spec spec.json --questions N
//!           [--key key.csv | --infer-key] [--key-sheet FILE …] [--roster roster.csv|.xlsx]
//!           [--clo clo.csv] --out DIR
//! omr add --project DIR <more inputs…>        (a later batch; review decisions carry over)
//! omr review list --project DIR [--lane marks] [--json]
//! omr review resolve --project DIR --item ID (--decision B [--reason CODE [--note T]] | --defer
//!                    | --escalate | --rescan | --undo)
//! omr key replace --project DIR --key key.csv [--reason CODE]
//! omr key set --project DIR [--form A] --question N --answer B [--reason CODE]
//! omr key read <key sheets…> --template iau-ccsit-v1 --questions N [--forms A,B] --out DIR
//! omr key summary --project DIR [--out FILE]
//! omr key confirm --project DIR [--version A] [--answer 7=B …]
//! omr release --project DIR [--reason CODE [--note T]]
//! omr export --project DIR [--out DIR] [--blackboard-column ID]
//! omr bench <corpus-dir> --template … --questions N --scratch DIR [--threads 1,2,4] [--first 30]
//! omr import remark <graded.xlsx…> --out DIR [--points FILE] [--dry-run]
//! omr compare remark --project DIR <graded.xlsx…> --out DIR [--points FILE] [--handwritten FILE]
//! ```
//!
//! Exit codes: 0 success; 2 usage or exam definition; 3 input; 4 project store; 5 scoring;
//! 6 review; 7 not found; 8 I/O; 70 internal; 130 cancelled.
#![forbid(unsafe_code)]

use clap::{ArgGroup, Args, Parser, Subcommand};
use omr_app::exam::{self, IdSchemeChoice};
use omr_app::export::{io_at, io_words, read_words, shell_arg};
use omr_app::review::ReviewReason;
use omr_app::{
    Action, AppError, Decision, ExamDefinition, ExamProject, GradeOptions, KeySource, Lane,
    MultiReviewPolicy, Progress, TemplateChoice,
};
use omr_forms::{ExamKey, SheetInstance, Template, TemplateSpec};
use omr_model::{BookletSerial, CancelMode, FormCode, PageNo};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

#[derive(Parser)]
#[command(
    name = "omr",
    bin_name = "omr",
    version = version(),
    about = "Mizan: sheets, grading, review and benchmarks",
    after_help = AFTER_HELP
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

/// What `omr --help` shows after the commands: the exit codes, and a first exam's commands.
const AFTER_HELP: &str = "\
Exit codes:
  0   done
  2   a flag or value the command cannot use, or an exam definition it refuses
  3   a file or folder given cannot be used
  4   the exam's saved project cannot be opened or changed
  5   the exam cannot be scored as it stands (no key yet, or key rows to decide)
  6   a review, key or release step was refused
  7   not found: no graded exam there, or no such item or question
  8   a file or folder could not be read or written
  70  an internal error

Examples:
  omr survey scans --key key.csv
  omr grade scans --template iau-ccsit-v1 --questions 30 --key key.csv --out exam1
  omr review list --project exam1";

/// What `--version` prints after `omr`: the build's version, then whether it is a test build and
/// its commit, or that it was built from source.
fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| omr_app::build::current().version_text())
}

#[derive(Subcommand)]
enum Cmd {
    /// List the answer-sheet templates.
    Templates {
        /// Print an example spec for sheets you print yourself (JSON) to start from.
        #[arg(long)]
        example_spec: bool,
    },
    /// Make sheets you print yourself.
    Sheet {
        #[command(subcommand)]
        cmd: SheetCmd,
    },
    /// Survey scans and propose the exam's definition before grading.
    ///
    /// Says what the sheets show (versions bubbled, rows answered, key sheets in the stack), in
    /// counts only, and proposes the exam definition from them and the given files, each value
    /// with where it came from. Exits 2 while the proposal asks a question: answer it with
    /// --answer (or change the files) and run it again. Nothing is written.
    Survey(SurveyArgs),
    /// Grade a stack of scans and write the results.
    ///
    /// Reads every sheet, matches it to a student, scores it against the key, and writes the
    /// result files and the exam's saved project into --out.
    Grade(GradeArgs),
    /// Add a later batch of scans to a graded exam.
    ///
    /// For example a second section scanned on another day: the exam is graded again, with
    /// every earlier review decision kept.
    Add(AddArgs),
    /// List and decide the review items of a graded exam.
    Review {
        #[command(subcommand)]
        cmd: ReviewCmd,
    },
    /// Read, confirm, replace or correct an exam's answer key.
    ///
    /// Read teacher-filled key sheets into a key file with a summary to check, confirm the key
    /// read from key sheets in a graded exam, replace a graded exam's key (for example the real
    /// key after --infer-key) or correct one entry (an audited regrade with a new key version).
    Key {
        #[command(subcommand)]
        cmd: KeyCmd,
    },
    /// Measure grading speed and time to a first result on a folder of scans.
    Bench(BenchArgs),
    /// Import Remark Office OMR's graded Excel exports.
    ///
    /// They become a key file with exact points per version, a CLO file and a version map.
    Import {
        #[command(subcommand)]
        cmd: ImportCmd,
    },
    /// Approve or replace a graded exam's CLO mapping.
    ///
    /// Approve the imported rows (an audited approval that takes the draft mark off the TP-154
    /// tables) or replace the mapping with a corrected CLO file. The outcomes are worked out
    /// again from the same scores; nothing is graded again.
    Clo {
        #[command(subcommand)]
        cmd: CloCmd,
    },
    /// Compare a graded exam with Remark's results for the same sheets.
    ///
    /// Writes a restricted report: its head-to-head figures stay inside the university.
    Compare {
        #[command(subcommand)]
        cmd: CompareCmd,
    },
    /// Release a graded exam's results and write the Blackboard upload.
    ///
    /// The instructor's deliberate act: refused while anything blocks release; then the result
    /// files are written again, with the Blackboard upload.
    Release {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Reason code recorded on the release (optional).
        #[arg(long)]
        reason: Option<String>,
        /// Note for the reason.
        #[arg(long, requires = "reason")]
        note: Option<String>,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:instructor")]
        operator: String,
    },
    /// Write every result file of a graded exam again.
    ///
    /// The results, the reports and the Blackboard upload.
    Export {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Export folder (default: the folder holding the project).
        #[arg(long)]
        out: Option<PathBuf>,
        /// Blackboard column ID, to update that column instead of making a new one.
        ///
        /// The number after `|` in a downloaded column header.
        #[arg(long)]
        blackboard_column: Option<String>,
    },
}

#[derive(Subcommand)]
enum SheetCmd {
    /// Render printable sheets (PDF) from a sheet spec.
    Render {
        /// The sheet spec (JSON), with or without its exam key.
        ///
        /// A spec with its key (`{"template": …, "exam_key_hex": "…"}`) prints more copies of
        /// that exam; a spec alone makes a new exam, with a key of its own.
        #[arg(long)]
        spec: PathBuf,
        /// Output PDF.
        #[arg(long)]
        out: PathBuf,
        /// Copies of each version, 1 to 10000; each sheet has its own number.
        ///
        /// For more sheets later, render again with more copies and print only the added ones,
        /// the last of each version: two sheets with one number are taken for one sheet scanned
        /// twice.
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=i64::from(MAX_COPIES)))]
        copies: u32,
        /// Where a new exam's key is written (default: the private key folder).
        ///
        /// The private key folder is `$OMR_KEY_DIR`, else `omr` in your data folder: `%APPDATA%`
        /// on Windows, `~/Library/Application Support` on macOS, `$XDG_DATA_HOME` or
        /// `~/.local/share` on Linux. The key goes in its `exam-keys` folder.
        #[arg(long)]
        key_out: Option<PathBuf>,
        /// Replace the key file already at --key-out.
        ///
        /// Sheets printed with the old key are then no longer accepted.
        #[arg(long)]
        new_key: bool,
    },
}

#[derive(Args, Clone)]
#[command(group(ArgGroup::new("sheet").required(true).args(["template", "spec"])))]
struct ExamArgs {
    /// The university's printed sheet, by name (see omr templates).
    #[arg(long, conflicts_with = "spec")]
    template: Option<String>,
    /// The spec of sheets you print yourself (JSON, with its exam key).
    #[arg(long)]
    spec: Option<PathBuf>,
    /// Questions used by the exam.
    #[arg(long)]
    questions: u16,
    /// Options per question (default: the sheet's).
    #[arg(long)]
    options: Option<u8>,
    /// Form (version) letters, comma separated.
    ///
    /// By default from the key file, else A,B on the university's sheet and the spec's forms on
    /// your own sheets.
    #[arg(long, value_delimiter = ',')]
    forms: Option<Vec<String>>,
    /// How a student cancels a mark (the marking convention).
    ///
    /// By default erase_only on the university's sheet; on your own sheets the spec's, which
    /// this may only repeat.
    #[arg(long, value_parser = ["erase_only", "cross_cancels", "fill_cancels_check"])]
    cancel_mode: Option<String>,
    /// When confident multiple marks go to review.
    #[arg(long, default_value = "never", value_parser = ["never", "always", "high_stakes"])]
    multi_review: String,
    /// High-stakes mode.
    #[arg(long)]
    high_stakes: bool,
    /// Student-ID scheme: iau, pnu, ksu or digits:N.
    ///
    /// By default iau on the university's sheet; on your own sheets the printed ID grid's: iau
    /// for 10 digits, else digits:N.
    #[arg(long)]
    id_scheme: Option<String>,
    /// Key-sheet marker digits, comma separated.
    ///
    /// A sheet whose every student-number column is bubbled with one of them, and that bubbles
    /// its version, is a key sheet, never a student; none turns detection in the stack off.
    #[arg(long, default_value = "0,9")]
    key_sheet_marker: String,
    /// Exam title.
    #[arg(long, default_value = "Exam")]
    title: String,
    /// Course code.
    #[arg(long, default_value = "")]
    course: String,
    /// Term label.
    #[arg(long, default_value = "")]
    term: String,
}

#[derive(Args)]
struct GradeArgs {
    /// Scan files and folders (PDF, JPEG, PNG, TIFF).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    #[command(flatten)]
    exam: ExamArgs,
    /// Answer key CSV (`question,A,B[,points]` or `form,Q1,Q2,…`).
    #[arg(long, conflicts_with = "infer_key")]
    key: Option<PathBuf>,
    /// Infer each form's key from the most common confident answers.
    ///
    /// The results cannot be released until the real key replaces it (omr key replace).
    #[arg(long)]
    infer_key: bool,
    /// A teacher-filled key sheet (scan or PDF; repeat for each file).
    ///
    /// Read as the students' sheets are, never graded as a student, and held until you confirm
    /// its key (omr key confirm). Key sheets inside the scans are found by the marker rule too.
    #[arg(long = "key-sheet")]
    key_sheet: Vec<PathBuf>,
    /// Roster CSV or XLSX (student_id, name, section).
    #[arg(long)]
    roster: Option<PathBuf>,
    /// CLO file CSV (clo, domain, title, plo, questions, weight, note).
    #[arg(long)]
    clo: Option<PathBuf>,
    /// Output folder (exports + `project.omrproj`).
    #[arg(long)]
    out: PathBuf,
    /// Worker threads (0 = all cores).
    #[arg(long, default_value_t = 0)]
    threads: usize,
    /// Report snapshot time (RFC 3339 UTC) for reproducible outputs.
    #[arg(long)]
    snapshot_time: Option<String>,
    /// Your name, as the audit log records it (1 to 64 characters).
    #[arg(long, default_value = "principal:operator")]
    operator: String,
    /// No progress lines.
    #[arg(long)]
    quiet: bool,
    /// Grade own sheets of an exam already graded into another folder.
    ///
    /// The same exam again, on purpose, or one version alone when the sheets of two versions
    /// have the same numbers.
    #[arg(long)]
    reuse_exam_id: bool,
}

#[derive(Args)]
struct SurveyArgs {
    /// Scan files and folders (PDF, JPEG, PNG, TIFF).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// The university's printed sheet, by name (default: iau-ccsit-v1).
    #[arg(long, conflicts_with = "spec")]
    template: Option<String>,
    /// The spec of sheets you print yourself (JSON, with its exam key).
    #[arg(long)]
    spec: Option<PathBuf>,
    /// Answer key CSV.
    #[arg(long)]
    key: Option<PathBuf>,
    /// A teacher-filled key sheet (repeat for each file).
    #[arg(long = "key-sheet")]
    key_sheet: Vec<PathBuf>,
    /// Roster CSV or XLSX.
    #[arg(long)]
    roster: Option<PathBuf>,
    /// CLO file CSV.
    #[arg(long)]
    clo: Option<PathBuf>,
    /// Questions used by the exam (checked against the key and the sheets).
    #[arg(long)]
    questions: Option<String>,
    /// Options per question.
    #[arg(long)]
    options: Option<String>,
    /// Form (version) letters, comma separated.
    #[arg(long)]
    forms: Option<String>,
    /// Student-ID scheme: iau | pnu | ksu | digits:N.
    #[arg(long)]
    id_scheme: Option<String>,
    /// Exam title.
    #[arg(long)]
    title: Option<String>,
    /// Course code.
    #[arg(long)]
    course: Option<String>,
    /// Term label.
    #[arg(long)]
    term: Option<String>,
    /// An answer to a question of the proposal (repeat for each).
    ///
    /// provisional-key, same-key, hold:C, key-versions:A,B, unlabelled-rows, questions:N,
    /// keep-questions:N, key-gaps, keep:FIELD, use:FIELD=VALUE, one-exam or keep-sheet. Each
    /// question prints the answers it takes.
    #[arg(long = "answer")]
    answer: Vec<String>,
    /// The exams folder the new exam's folder is proposed in.
    #[arg(long, default_value = ".")]
    workspace: PathBuf,
    /// Worker threads (0 = all cores).
    #[arg(long, default_value_t = 0)]
    threads: usize,
    /// The survey and the proposal as JSON.
    #[arg(long)]
    json: bool,
    /// No progress lines.
    #[arg(long)]
    quiet: bool,
}

#[derive(Args)]
struct AddArgs {
    /// Scan files and folders of the new batch (PDF, JPEG, PNG, TIFF).
    #[arg(required = true)]
    inputs: Vec<PathBuf>,
    /// Graded output folder or its `project.omrproj`.
    #[arg(long)]
    project: PathBuf,
    /// Worker threads (0 = all cores).
    #[arg(long, default_value_t = 0)]
    threads: usize,
    /// Report snapshot time (RFC 3339 UTC); default: the exam's.
    #[arg(long)]
    snapshot_time: Option<String>,
    /// Your name, as the audit log records it (1 to 64 characters).
    #[arg(long, default_value = "principal:operator")]
    operator: String,
    /// Skip re-exporting.
    #[arg(long)]
    no_export: bool,
    /// No progress lines.
    #[arg(long)]
    quiet: bool,
}

#[derive(Subcommand)]
enum ReviewCmd {
    /// List the open review items in queue order.
    List {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Only the items of this lane.
        #[arg(long, ignore_case = true, value_parser = ["marks", "identity", "capture", "scoring"])]
        lane: Option<String>,
        /// JSON output.
        #[arg(long)]
        json: bool,
        /// Write each item's crop (PNG) into this folder.
        ///
        /// A restricted export, with a signed manifest, recorded in the audit log.
        #[arg(long)]
        crops: Option<PathBuf>,
        /// Show student numbers in full (recorded in the audit log).
        ///
        /// By default only their last 3 digits are shown.
        #[arg(long)]
        reveal: bool,
    },
    /// Record a review decision and write the result files again.
    #[command(group(
        ArgGroup::new("action")
            .required(true)
            .args(["decision", "defer", "escalate", "rescan", "undo"])
    ))]
    Resolve {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Item ID (from `review list`); not needed for `--undo`.
        #[arg(long, required_unless_present = "undo")]
        item: Option<u64>,
        /// The decision: a letter, blank, multi:A+C, student:ID, form:B, ack…
        ///
        /// A letter (A, B…), blank, multi:A+C, unreadable, student:ID, not-on-roster, form:B,
        /// ack or void. A probable mis-key (SCO-001): a letter changes the key to it, multi
        /// accepts the key or the flagged option, void drops the question, and ack with
        /// --reason and --note keeps the key.
        #[arg(long)]
        decision: Option<String>,
        /// Apply the decision to the item's whole group.
        #[arg(long, requires = "decision")]
        group: bool,
        /// Defer to the end of the queue.
        #[arg(long, conflicts_with_all = ["decision", "escalate", "rescan", "undo"])]
        defer: bool,
        /// Escalate to the instructor.
        #[arg(long, conflicts_with_all = ["decision", "rescan", "undo"])]
        escalate: bool,
        /// Add to the rescan pull list.
        #[arg(long, conflicts_with_all = ["decision", "undo"])]
        rescan: bool,
        /// Undo the latest review event.
        #[arg(long, conflicts_with_all = ["decision", "item"])]
        undo: bool,
        /// Reason code, needed when the decision differs from the suggestion.
        ///
        /// For example AMBIGUOUS_MARK, ERASURE_RESIDUE, TEMPLATE_MISALIGN, ID_CORRECTION or
        /// OTHER.
        #[arg(long)]
        reason: Option<String>,
        /// Note for the reason (required with OTHER).
        #[arg(long, requires = "reason")]
        note: Option<String>,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:reviewer")]
        reviewer: String,
        /// Skip re-exporting.
        #[arg(long)]
        no_export: bool,
    },
}

#[derive(Subcommand)]
enum KeyCmd {
    /// Read filled key sheets into a key file and a summary to check.
    ///
    /// Every sheet given is a key sheet. Writes key.csv (the --key layout; a row not read
    /// clearly is left empty, never guessed) and key_summary.html (per version, each question's
    /// answer as read beside its bubble row; rows to check highlighted). Exit 5 when a sheet
    /// cannot be read or a row needs your decision.
    Read {
        /// Key-sheet files or folders (PDF, JPEG, PNG, TIFF).
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[command(flatten)]
        exam: ExamArgs,
        /// Output folder for key.csv and key_summary.html.
        ///
        /// A new folder is made readable by you only on Linux and macOS; on Windows it has the
        /// access of the folder it is made in.
        #[arg(long)]
        out: PathBuf,
        /// Worker threads (0 = all cores).
        #[arg(long, default_value_t = 0)]
        threads: usize,
    },
    /// Write the key summary of a graded exam's key sheets (HTML).
    ///
    /// Lists the rows that need your decision.
    Summary {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// HTML file to write (default: key_sheet_summary.html in the exam folder).
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Confirm the key read from key sheets, after checking its summary.
    ///
    /// The hold lifts, the key is published (audited, naming the scans and you) and the exam is
    /// scored.
    Confirm {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Confirm one version only.
        ///
        /// By default every version read and not yet confirmed.
        #[arg(long)]
        version: Option<String>,
        /// Decide a row first: 7=B, 7=A|C (both accepted) or 7=* (void).
        ///
        /// A:7=B names the version. Repeat for each row.
        #[arg(long, allow_hyphen_values = true)]
        answer: Vec<String>,
        /// Reason code (optional).
        #[arg(long)]
        reason: Option<String>,
        /// Note for the reason.
        #[arg(long, requires = "reason")]
        note: Option<String>,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:instructor")]
        operator: String,
        /// Skip re-exporting.
        #[arg(long)]
        no_export: bool,
    },
    /// Replace the whole key from a key file or from key sheets.
    ///
    /// A key file takes the layouts of grade --key. Key sheets (--from-key-sheets) are stored
    /// with the exam's scans and held until you confirm the key summary with omr key confirm,
    /// which records them as the key's source.
    Replace {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Answer key CSV.
        #[arg(long, required_unless_present = "from_key_sheets")]
        key: Option<PathBuf>,
        /// Key-sheet files (filled answer sheets) to add to the exam.
        #[arg(long, num_args = 1.., conflicts_with = "key")]
        from_key_sheets: Vec<PathBuf>,
        /// Reason code (default KEY_ERROR).
        #[arg(long)]
        reason: Option<String>,
        /// Note for the reason.
        #[arg(long, requires = "reason")]
        note: Option<String>,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:instructor")]
        operator: String,
        /// Skip re-exporting.
        #[arg(long)]
        no_export: bool,
        /// No progress lines.
        #[arg(long)]
        quiet: bool,
    },
    /// Set one key entry (a mis-key correction).
    Set {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Form letter (default: the first form).
        #[arg(long)]
        form: Option<String>,
        /// Question number (1-based, as printed).
        #[arg(long)]
        question: u32,
        /// B, A|C (several accepted), * (void), or "" (missing).
        #[arg(long, allow_hyphen_values = true)]
        answer: String,
        /// Reason code (default KEY_ERROR).
        #[arg(long)]
        reason: Option<String>,
        /// Note for the reason.
        #[arg(long, requires = "reason")]
        note: Option<String>,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:instructor")]
        operator: String,
        /// Skip re-exporting.
        #[arg(long)]
        no_export: bool,
    },
}

#[derive(Subcommand)]
enum ImportCmd {
    /// Read Remark's graded workbooks into key.csv, clo.csv and a version map.
    ///
    /// The workbooks are Excel exports of the Advanced Grade reports: the Student Response
    /// Report with the answer key, and the Student Statistics Report with the learning
    /// objectives. After a summary, writes key.csv (per-version keys, exact points per
    /// question, every Remark total reproduced), clo.csv (the learning objectives as weight-1
    /// CLO mappings marked "imported, needs review") and version_map.csv. Several workbooks of
    /// one exam (sections, versions) merge into one key per version. Key sheets Remark graded
    /// as students are reported, never students. Remark's .rmx and .aky files are never read.
    Remark {
        /// The graded workbooks (.xlsx).
        #[arg(required = true)]
        workbooks: Vec<PathBuf>,
        /// Output folder (not a sync or network folder).
        ///
        /// A new folder is made readable by you only on Linux and macOS; on Windows it has the
        /// access of the folder it is made in.
        #[arg(long, required_unless_present = "dry_run")]
        out: Option<PathBuf>,
        /// Points per question, when the totals do not determine them.
        ///
        /// `question,points` or `question,points_A,points_B`; empty cells are derived.
        #[arg(long)]
        points: Option<PathBuf>,
        /// Show the summary only; write nothing.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
enum CloCmd {
    /// Approve the imported item → CLO rows after you have reviewed them.
    ///
    /// For example Remark's learning objectives, marked "imported, needs review". The approval
    /// is recorded with the approver's name, and the TP-154 tables lose their draft mark.
    Approve {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// Who approves (the course coordinator or quality officer), as recorded.
        #[arg(long)]
        approver: String,
        /// What was checked (kept as a salted reference in the audit log).
        #[arg(long, default_value = "")]
        note: String,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:coordinator")]
        operator: String,
        /// Skip re-exporting the result files.
        #[arg(long)]
        no_export: bool,
    },
    /// Replace the CLOs and the item → CLO mapping with a CLO file.
    ///
    /// The file takes the --clo layout, for example the imported clo.csv after correcting its
    /// domains and rows. Imported rows stay proposed until approved.
    Replace {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// The CLO file.
        ///
        /// Its columns: clo,domain,title,plo,questions,weight,note[,form,status,source].
        #[arg(long)]
        clo: PathBuf,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:coordinator")]
        operator: String,
        /// Skip re-exporting the result files.
        #[arg(long)]
        no_export: bool,
    },
}

#[derive(Subcommand)]
enum CompareCmd {
    /// Compare a graded exam with Remark's workbooks of the same sheets.
    ///
    /// Per question (Remark's reading, ours and our status, every difference with its
    /// bubble-row crop), per student (weighted totals, letter grades), identity differences,
    /// and the key sheets Remark graded as students with their effect on its statistics.
    /// Writes parallel_run.html and CSV files marked Restricted into --out. The totals are the
    /// exam's own (its points, voids and policy). The report alone holds nothing; with --queue
    /// every settled difference from an auto-accepted answer waits in review and holds release
    /// until it is decided.
    Remark {
        /// Graded output folder or its `project.omrproj`.
        #[arg(long)]
        project: PathBuf,
        /// The graded workbooks (.xlsx).
        #[arg(required = true)]
        workbooks: Vec<PathBuf>,
        /// Report folder (not a sync or network folder).
        ///
        /// A new folder is made readable by you only on Linux and macOS; on Windows it has the
        /// access of the folder it is made in.
        #[arg(long)]
        out: PathBuf,
        /// Points the instructor gives (else derived from the workbooks).
        #[arg(long)]
        points: Option<PathBuf>,
        /// Handwritten student numbers, when known (`file,page,student_id`).
        #[arg(long)]
        handwritten: Option<PathBuf>,
        /// Leave the bubble-row crops out of the report.
        #[arg(long)]
        no_crops: bool,
        /// Queue each difference on an answer this exam auto-accepted for review.
        ///
        /// Each holds release until it is decided, and each decision is recorded as a field
        /// label.
        #[arg(long)]
        queue: bool,
        /// Your name, as the audit log records it (1 to 64 characters).
        #[arg(long, default_value = "principal:instructor")]
        operator: String,
    },
}

#[derive(Args)]
struct BenchArgs {
    /// Scan files and folders to measure on.
    #[arg(required = true)]
    corpus: Vec<PathBuf>,
    #[command(flatten)]
    exam: ExamArgs,
    /// Thread counts, comma separated.
    #[arg(long, value_delimiter = ',', default_value = "1,2,4")]
    threads: Vec<usize>,
    /// Sheets for the time-to-first-result run.
    #[arg(long, default_value_t = 30)]
    first: usize,
    /// Repeats per thread count (best is reported).
    #[arg(long, default_value_t = 1)]
    repeat: usize,
    /// Scratch folder for the end-to-end runs.
    ///
    /// A test exam, with copies of the scans, is saved there while the run lasts and removed
    /// when it ends. It has no default, so that no copy is left in the system's temporary
    /// folder when a run is cut short.
    #[arg(long)]
    scratch: PathBuf,
    /// Write the JSON report here.
    #[arg(long)]
    out: Option<PathBuf>,
}

/// Why a command failed: a mistake in how it was called, or what the exam's work refused.
enum CliError {
    /// A flag or a value the command cannot use, and what to write instead (exit 2).
    Usage(String),
    /// What the exam's work refused, with its own exit code.
    App(AppError),
}

impl From<AppError> for CliError {
    fn from(e: AppError) -> Self {
        CliError::App(e)
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Usage(m) => f.write_str(m),
            CliError::App(e) => e.fmt(f),
        }
    }
}

impl CliError {
    /// The exit code: 2 for a usage mistake, else the refusal's own.
    fn exit_code(&self) -> i32 {
        match self {
            CliError::Usage(_) => 2,
            CliError::App(e) => e.exit_code(),
        }
    }
}

/// A usage mistake: what was given, and what to write instead.
fn usage(m: impl Into<String>) -> CliError {
    CliError::Usage(m.into())
}

/// The actor the audit log records for the name given with `--{flag}`: checked and written as
/// the desktop app does (`omr_app::app::operator_principal`), so every event names its actor
/// alike. A name the log cannot hold is a usage error.
fn actor(flag: &str, name: &str) -> Result<String, CliError> {
    omr_app::app::operator_principal(name).map_err(|e| match e {
        AppError::Input(why) => usage(format!("--{flag}: {why}")),
        e => e.into(),
    })
}

/// Spec file: `{ "template": TemplateSpec, "exam_key_hex": "…" }` or a bare TemplateSpec, in any
/// encoding a text file comes in (`exam::decode_text`): Windows PowerShell 5.1 saves
/// `omr templates --example-spec > spec.json` as UTF-16.
fn read_spec(path: &Path) -> Result<(TemplateSpec, Option<String>), AppError> {
    let text = exam::decode_text(&read_file(path)?);
    let v: Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Input(format!("{}: not JSON: {e}", path.display())))?;
    let (t, key) = match v.get("template") {
        Some(t) => (
            t.clone(),
            v.get("exam_key_hex")
                .and_then(Value::as_str)
                .map(str::to_string),
        ),
        None => (v, None),
    };
    let spec: TemplateSpec = serde_json::from_value(t)
        .map_err(|e| AppError::Input(format!("{}: not a sheet spec: {e}", path.display())))?;
    Ok((spec, key))
}

fn cancel_mode(s: &str) -> Result<CancelMode, CliError> {
    match s {
        "erase_only" => Ok(CancelMode::EraseOnly),
        "cross_cancels" => Ok(CancelMode::CrossCancels),
        "fill_cancels_check" => Ok(CancelMode::FillCancelsCheck),
        o => Err(usage(format!(
            "--cancel-mode {o}: use erase_only, cross_cancels or fill_cancels_check"
        ))),
    }
}

/// A marking convention as `--cancel-mode` names it.
fn cancel_mode_name(m: CancelMode) -> &'static str {
    match m {
        CancelMode::EraseOnly => "erase_only",
        CancelMode::CrossCancels => "cross_cancels",
        CancelMode::FillCancelsCheck => "fill_cancels_check",
    }
}

/// The marking convention an own sheet prints, which its spec names (§6.5), as the desktop app
/// takes it: `--cancel-mode` may only repeat it. A spec that names none cannot have printed sheets
/// (lint L14).
fn printed_cancel_mode(
    path: &Path,
    spec: &TemplateSpec,
    typed: Option<CancelMode>,
) -> Result<CancelMode, CliError> {
    match (spec.cancel_mode, typed) {
        (None, _) => Err(AppError::Definition(format!(
            "{}: the sheet spec sets no cancel_mode, so the marking convention printed on its \
             sheets is unknown; give the spec file the sheets were rendered from",
            path.display()
        ))
        .into()),
        (Some(printed), Some(t)) if t != printed => Err(usage(format!(
            "--cancel-mode {}: the sheets print {}; leave --cancel-mode out",
            cancel_mode_name(t),
            cancel_mode_name(printed)
        ))),
        (Some(printed), _) => Ok(printed),
    }
}

fn definition(a: &ExamArgs, key_forms: Option<Vec<String>>) -> Result<ExamDefinition, CliError> {
    let typed = a.cancel_mode.as_deref().map(cancel_mode).transpose()?;
    // Legacy sheets print erase_only; an own sheet prints its spec's.
    let mut cm = typed.unwrap_or(CancelMode::EraseOnly);
    let (template, options, default_forms, key_hex) = match (&a.template, &a.spec) {
        (Some(t), None) => (
            TemplateChoice::Legacy(t.clone()),
            5,
            vec!["A".to_string(), "B".to_string()],
            None,
        ),
        (None, Some(p)) => {
            let (spec, key) = read_spec(p)?;
            cm = printed_cancel_mode(p, &spec, typed)?;
            let opts = spec.options.max();
            let forms = (1..=spec.forms)
                .map(|f| FormCode(f).letter().to_string())
                .collect();
            (TemplateChoice::Generated(Box::new(spec)), opts, forms, key)
        }
        _ => return Err(usage("give --template NAME or --spec spec.json")),
    };
    let forms = a
        .forms
        .clone()
        .or(key_forms)
        .unwrap_or(default_forms)
        .into_iter()
        .map(|f| f.trim().to_uppercase())
        .collect();
    let mut d = ExamDefinition::new(
        &a.title,
        template,
        a.questions,
        a.options.unwrap_or(options),
        forms,
        cm,
    );
    d.course_code = a.course.clone();
    d.term = a.term.clone();
    d.multi_review = match a.multi_review.as_str() {
        "never" => MultiReviewPolicy::Never,
        "always" => MultiReviewPolicy::Always,
        "high_stakes" => MultiReviewPolicy::HighStakes,
        o => {
            return Err(usage(format!(
                "--multi-review {o}: use never, always or high_stakes"
            )));
        }
    };
    d.high_stakes = a.high_stakes;
    d.id_scheme = match a.id_scheme.as_deref() {
        // Own sheets: the scheme of the printed ID grid, so the default never disagrees with
        // the sheet (a 9-digit grid read under the 10-digit IAU scheme fails every booklet).
        None => match &d.template {
            TemplateChoice::Generated(spec) if spec.id_digits > 0 => {
                IdSchemeChoice::for_grid(usize::from(spec.id_digits))
            }
            _ => IdSchemeChoice::Iau,
        },
        Some("iau") => IdSchemeChoice::Iau,
        Some("pnu") => IdSchemeChoice::Pnu,
        Some("ksu") => IdSchemeChoice::Ksu,
        Some(s) => match s.strip_prefix("digits:").and_then(|n| n.parse().ok()) {
            Some(n) => IdSchemeChoice::Digits(n),
            None => {
                return Err(usage(format!(
                    "--id-scheme {s}: use iau, pnu, ksu or digits:N"
                )));
            }
        },
    };
    d.key_sheets = match a.key_sheet_marker.trim() {
        "none" | "off" => omr_app::KeySheetRule::off(),
        m => {
            let markers = m
                .split(',')
                .map(|t| match t.trim().as_bytes() {
                    [c] if c.is_ascii_digit() => Ok(c - b'0'),
                    _ => Err(usage(format!(
                        "--key-sheet-marker {m}: give digits separated by commas (e.g. 0,9), or \
                         none"
                    ))),
                })
                .collect::<Result<Vec<u8>, CliError>>()?;
            omr_app::KeySheetRule {
                markers,
                ..omr_app::KeySheetRule::default()
            }
        }
    };
    d.page_code_key_hex = key_hex;
    // A new exam holds a sheet bubbling a version it does not declare (§10.3 backstop).
    d.hold_undeclared_versions = true;
    d.exam_id = d.derived_exam_id();
    Ok(d)
}

/// Reads an input file; a failure names the file, with what went wrong in words (a folder in its
/// place is said as a folder).
fn read_file(p: &Path) -> Result<Vec<u8>, AppError> {
    std::fs::read(p).map_err(|e| AppError::Input(format!("{}: {}", p.display(), read_words(p, &e))))
}

/// Writes a file private to the user (`omr_app::keys::write_private`); a failure names the file.
fn write_private(p: &Path, bytes: &[u8]) -> Result<(), AppError> {
    omr_app::keys::write_private(p, bytes).map_err(|e| io_at(p, e))
}

fn key_forms_of(path: &Path) -> Option<Vec<String>> {
    exam::key_file_forms(&std::fs::read(path).ok()?)
}

fn reason_of(code: Option<&str>, note: Option<&str>) -> Option<ReviewReason> {
    code.map(|c| ReviewReason::with_note(c, note.unwrap_or("")))
}

fn cmd_templates(example: bool) -> Result<(), AppError> {
    if example {
        // A fresh exam ID every time (SEC-04: two exams never share one), and the IAU
        // 10-digit student number grid.
        let mut spec = TemplateSpec::standard(
            omr_model::ExamId(uuid::Uuid::now_v7()),
            40,
            4,
            CancelMode::EraseOnly,
        );
        spec.id_digits = 10;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({"template": spec}))
                .map_err(|e| AppError::Internal(e.to_string()))?
        );
        return Ok(());
    }
    println!("The university's printed sheet (--template NAME):");
    for (n, d) in exam::LEGACY_TEMPLATES {
        println!("  {n:<14} {d}");
    }
    println!("Sheets you print yourself (--spec spec.json):");
    println!(
        "  A4, with corner marks, a page code and row marks; 2 to 10 options; one or more forms."
    );
    println!("  omr templates --example-spec > spec.json writes a spec to start from.");
    Ok(())
}

/// Where `sheet render` keeps a new exam's spec and page-code key: `--key-out`, else the
/// device's private key folder (never beside the PDF, which goes to the print shop).
fn key_file_path(key_out: Option<&Path>, exam: &omr_model::ExamId) -> Result<PathBuf, CliError> {
    if let Some(p) = key_out {
        return Ok(p.to_path_buf());
    }
    let dir = omr_app::keys::key_dir().ok_or_else(|| {
        usage(format!(
            "no private folder for the exam key ({} is not set): pass --key-out PATH",
            omr_app::keys::Platform::current().data_var()
        ))
    })?;
    Ok(dir.join("exam-keys").join(format!("{exam}.json")))
}

/// A new exam's key file that `sheet render` wrote, and what the file it replaced held.
struct WrittenKey {
    path: PathBuf,
    replaced: Option<Vec<u8>>,
}

impl WrittenKey {
    /// Takes the key file back, and puts back the one it replaced, in one step: its sheets were
    /// not written. A key that cannot be put back is said, naming the file, which then holds the
    /// new key.
    fn take_back(self) {
        match &self.replaced {
            Some(old) => {
                if let Err(e) = omr_app::keys::write_private(&self.path, old) {
                    eprintln!(
                        "omr: {}: the old key could not be put back ({}); the file holds the new \
                         key, whose sheets were not written. Sheets printed with the old key are \
                         now foreign (IDN-002), unless you put back a copy of the old key file",
                        self.path.display(),
                        io_words(&e)
                    );
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }
}

/// Writes a new exam's sheet spec and page-code key to `kp` as a new private file; a file there is
/// replaced only with `new_key`, and then in one step (the new key is written beside it first),
/// so that a new key that cannot be written leaves the old one in place. A file that stands where
/// the folder of `kp` (by default `exam-keys` in the private key folder), or a folder it is in,
/// goes is named after `kp`, with what to do about it.
fn write_exam_key(
    kp: &Path,
    spec: &TemplateSpec,
    key_hex: &str,
    new_key: bool,
) -> Result<WrittenKey, AppError> {
    let bytes = serde_json::to_vec_pretty(&json!({"template": spec, "exam_key_hex": key_hex}))
        .map_err(|e| AppError::Internal(e.to_string()))?;
    if let Some(dir) = kp.parent().filter(|d| !d.as_os_str().is_empty()) {
        omr_app::keys::create_private_dir(dir).map_err(|e| {
            omr_app::keys::file_in_place_at(kp, dir, &e).unwrap_or_else(|| io_at(dir, e))
        })?;
    }
    let replaced = if new_key && kp.exists() {
        Some(std::fs::read(kp).map_err(|e| io_at(kp, e))?)
    } else {
        None
    };
    if replaced.is_some() {
        write_private(kp, &bytes)?;
    } else {
        omr_app::keys::write_private_new(kp, &bytes).map_err(|e| io_at(kp, e))?;
    }
    Ok(WrittenKey {
        path: kp.to_path_buf(),
        replaced,
    })
}

/// The most copies of one version, and how far the sheet numbers of two versions are apart.
const MAX_COPIES: u32 = 10_000;

/// The pages to print: `copies` sheets of each version, every sheet with a number of its own
/// (§6.7), which stays the same when more copies, or another version, are printed later.
fn sheets<'a>(t: &'a Template, key: &'a ExamKey, copies: u32) -> Vec<SheetInstance<'a>> {
    let mut out = Vec::new();
    for f in 1..=t.spec().forms {
        for c in 1..=copies {
            let serial = BookletSerial(u32::from(f - 1) * MAX_COPIES + c);
            for p in 1..=t.page_count() {
                out.push(SheetInstance::new(t, key, FormCode(f), PageNo(p)).with_serial(serial));
            }
        }
    }
    out
}

fn cmd_render(
    spec: &Path,
    out: &Path,
    copies: u32,
    key_out: Option<&Path>,
    new_key: bool,
) -> Result<(), CliError> {
    let (mut spec, key_hex) = read_spec(spec)?;
    let (key_hex, key_file) = match key_hex {
        // The spec carries its key: the same exam (e.g. more copies).
        Some(k) => (k, None),
        // A bare spec: a new exam, with a fresh exam ID and page-code key (SEC-04), kept in
        // a private file that is never overwritten (printed sheets would become foreign).
        None => {
            spec.exam = omr_model::ExamId(uuid::Uuid::now_v7());
            let kp = key_file_path(key_out, &spec.exam)?;
            if kp.exists() && !new_key {
                return Err(AppError::Input(format!(
                    "{} already holds an exam key: sheets printed with it would no longer be \
                     accepted if it were replaced. Render more copies with `--spec {}`, or pass \
                     --new-key to replace it on purpose",
                    kp.display(),
                    shell_arg(&kp)
                ))
                .into());
            }
            let mut k = [0u8; 32];
            rand::fill(&mut k);
            (hex::encode(k), Some(kp))
        }
    };
    let kb: [u8; 32] = hex::decode(key_hex.trim())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| AppError::Definition("exam_key_hex must be 64 hex characters".into()))?;
    let key = ExamKey::from_bytes(kb);
    let t = Template::build(spec).map_err(|e| AppError::Definition(format!("sheet spec: {e}")))?;
    let inst = sheets(&t, &key, copies);
    let pdf = omr_forms::render::sheets_pdf(&inst, &t.spec().title)
        .map_err(|e| AppError::Internal(format!("render: {e}")))?;
    // The sheets are made: a new exam's key file is written before them, so that no sheet is
    // ever without its key, and taken back when they cannot be written. The PDF is written whole
    // or not at all (beside its place first), so that a write that stops leaves no cut-off PDF.
    let written = match &key_file {
        Some(kp) => Some(write_exam_key(kp, t.spec(), &key_hex, new_key)?),
        None => None,
    };
    if let Err(e) = omr_app::keys::write_private(out, &pdf) {
        if let Some(w) = written {
            w.take_back();
        }
        return Err(io_at(out, e).into());
    }
    if let Some(w) = &written {
        if w.replaced.is_some() {
            eprintln!(
                "replacing {}: sheets printed with the old key are now foreign (IDN-002)",
                w.path.display()
            );
        }
        eprintln!(
            "new exam {}: its sheet spec and page-code key are in {} (private: anyone with it \
             can print sheets this exam accepts); grade with `--spec {}`",
            t.spec().exam,
            w.path.display(),
            shell_arg(&w.path)
        );
    }
    println!(
        "{}: {} page(s), {} form(s) × {copies} cop(y/ies), template sha384 {}…",
        out.display(),
        inst.len(),
        t.spec().forms,
        &t.hash_hex()[..16]
    );
    Ok(())
}

fn build_def(g: &GradeArgs) -> Result<ExamDefinition, CliError> {
    let key_forms = g.key.as_deref().and_then(key_forms_of);
    let mut d = definition(&g.exam, key_forms)?;
    if let Some(k) = &g.key {
        let k = exam::read_key_file_full(&read_file(k)?, &d.forms, d.questions, d.options)?;
        if let Some(w) = k.ignored_warning(d.questions) {
            eprintln!("warning: {w}");
        }
        d.key = KeySource::Provided { forms: k.forms };
        d.set_key_points(&k.points);
    } else if g.infer_key {
        d.key = KeySource::Inferred;
    }
    if let Some(r) = &g.roster {
        // Read as what the file holds, whatever its name, as the desktop app reads it; what is
        // wrong names the file's lines (a workbook's rows).
        let roster = omr_app::define::read_roster_file(r)?;
        // Student numbers are masked on the terminal (logs keep no full number, SEC-16).
        for w in d.import_roster_file(roster)? {
            eprintln!("{}", roster_warning(&w));
        }
    }
    if let Some(c) = &g.clo {
        d.outcomes = Some(exam::read_clo_csv(&read_file(c)?, d.questions)?);
    }
    d.validate()?;
    Ok(d)
}

/// A roster's warning as the terminal says it, its student numbers masked: one that names the
/// student's line in the file (`roster line 3: no name`, a workbook's `roster row 3`) as it is,
/// any other after `roster: `, so that none reads `roster: roster line 3`.
fn roster_warning(w: &str) -> String {
    let w = omr_app::export::mask_numbers(w);
    if w.starts_with("roster ") {
        w
    } else {
        format!("roster: {w}")
    }
}

fn project_dir(p: &Path) -> PathBuf {
    if p.join("project.omr").exists() || p.extension().is_some_and(|e| e == "omrproj") {
        p.to_path_buf()
    } else {
        p.join("project.omrproj")
    }
}

/// How a choice of the proposal is made on the command line.
fn cli_choice(a: &omr_app::propose::ChoiceAction) -> String {
    use omr_app::propose::{ChoiceAction, FieldId};
    let flag = |f: FieldId| match f {
        FieldId::Scans => "other scans".into(),
        FieldId::Sheet => "--template NAME or --spec FILE".into(),
        FieldId::Key => "--key FILE".into(),
        FieldId::KeySheets => "--key-sheet FILE".into(),
        FieldId::Remark => "omr import remark, then --key".into(),
        FieldId::Versions => "--forms A,B".into(),
        FieldId::Folder => "--workspace DIR".into(),
        f => format!("--{} VALUE", f.name()),
    };
    match a {
        ChoiceAction::Answer(x) => format!("--answer {}", x.token()),
        ChoiceAction::Pick(f) | ChoiceAction::Type(f) => flag(*f),
        ChoiceAction::Clear(f) => format!("leave out {}", flag(*f)),
        ChoiceAction::Survey => "run omr survey again".into(),
    }
}

/// Says on stderr, before a run and also with --quiet (these are not progress lines), what the
/// run will not read of the scan files and folders it was given
/// (`omr_app::ingest::collect_inputs`): each folder below a named folder that cannot be read,
/// and the files of other types left out, the first five named by their place in the named
/// folder. A named folder is shown as given; what was found in it is masked as `review list`
/// masks it, so a folder or a file saved under a student number never shows it. A named folder
/// that cannot be read is an input error.
fn report_inputs(inputs: &[PathBuf]) -> Result<(), AppError> {
    let found = omr_app::ingest::collect_inputs(inputs)?;
    let mask = |p: &Path| omr_app::export::mask_numbers(&p.display().to_string());
    // The named folder a path was found in, and the path's place in it, masked.
    let place = |f: &Path| match inputs
        .iter()
        .find_map(|i| Some((i, f.strip_prefix(i).ok()?)))
    {
        Some((named, rest)) => (Some(named), mask(rest)),
        None => (None, mask(f)),
    };
    for (folder, why) in &found.unreadable {
        let shown = match place(folder) {
            (Some(named), rest) => named.join(rest).display().to_string(),
            (None, all) => all,
        };
        eprintln!(
            "warning: {shown} could not be read ({why}): any scans in it are not in this run"
        );
    }
    let n = found.left_out.len();
    if n > 0 {
        let names: Vec<String> = found.left_out.iter().take(5).map(|f| place(f).1).collect();
        eprintln!(
            "left out {n} file(s) that are not PDF, JPEG, PNG or TIFF: {}{}",
            names.join(", "),
            if n > 5 {
                format!(" and {} more", n - 5)
            } else {
                String::new()
            }
        );
    }
    Ok(())
}

/// The progress lines of a run on stderr, none with `quiet`: `{verb} N page(s) on W worker(s)`
/// when it starts, every 25th page and the last with the share done and about how long is left,
/// then each step after the pages in words ([`progress_words`]).
fn progress_lines(verb: &'static str, quiet: bool) -> impl Fn(&Progress) + Sync {
    let words = progress_words(verb);
    move |p: &Progress| {
        if !quiet && let Some(line) = words(p) {
            eprintln!("{line}")
        }
    }
}

/// The line a progress event gives, if any ([`progress_lines`]). The first page done is kept,
/// with its time: the pace is measured from it ([`pages_done`]).
fn progress_words(verb: &'static str) -> impl Fn(&Progress) -> Option<String> + Sync {
    let first = std::sync::OnceLock::new();
    move |p: &Progress| match p {
        Progress::Started { pages, workers } => {
            Some(format!("{verb} {pages} page(s) on {workers} worker(s)"))
        }
        Progress::Page {
            done,
            total,
            elapsed_ms,
            ..
        } => {
            let from = *first.get_or_init(|| (*done, *elapsed_ms));
            (*done == *total || *done % 25 == 0)
                .then(|| format!("  {}", pages_done(*done, *total, *elapsed_ms, from)))
        }
        Progress::Stage(s) => Some(format!("  {}", stage_words(s))),
        _ => None,
    }
}

/// `25/150 pages (17 %), about 40 s left`: the time left is the pages left times the time per
/// page since `from`, the pages done and the milliseconds then. `from` is a run's first page, so
/// that the time the run takes to read its files before it counts for no page. The last page
/// has no time left to say, and until a page after `from` there is no pace.
fn pages_done(done: usize, total: usize, elapsed_ms: f64, from: (usize, f64)) -> String {
    if done >= total {
        return format!("{done}/{total} pages (100 %)");
    }
    let share = ((done * 100 + total / 2) / total).min(99);
    let (from_done, from_ms) = from;
    if done <= from_done {
        return format!("{done}/{total} pages ({share} %)");
    }
    let left = (elapsed_ms - from_ms) / (done - from_done) as f64 * (total - done) as f64 / 1e3;
    format!(
        "{done}/{total} pages ({share} %), about {} left",
        time_words(left)
    )
}

/// A time in seconds, rounded: `40 s`, or `3 min` from a minute on.
fn time_words(seconds: f64) -> String {
    let s = seconds.round().max(1.0) as u64;
    if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min", (s + 30) / 60)
    }
}

/// A step of a run after its pages, in words.
fn stage_words(stage: &str) -> String {
    match stage {
        "batch" => "deciding the answers…".into(),
        "identity" => "matching sheets to students…".into(),
        "scoring" => "scoring…".into(),
        "store" => "saving…".into(),
        other => format!("{other}…"),
    }
}

fn cmd_survey(a: SurveyArgs) -> Result<(), CliError> {
    use omr_app::define::Sheet;
    use omr_app::propose::{Answer, Context, Given, Level, propose};
    let sheet = match (&a.template, &a.spec) {
        (_, Some(p)) => Sheet::Spec(p.clone()),
        (Some(t), None) => Sheet::Template(t.clone()),
        (None, None) => Sheet::Template("iau-ccsit-v1".into()),
    };
    let answers = a
        .answer
        .iter()
        .map(|t| Answer::parse(t).map_err(usage))
        .collect::<Result<Vec<_>, _>>()?;
    let mut given = Given::new(sheet, a.inputs.clone());
    given.key = a.key.clone();
    given.key_sheets = a.key_sheet.clone();
    given.roster = a.roster.clone();
    given.clo = a.clo.clone();
    given.answers = answers;
    let t = &mut given.typed;
    t.questions = a.questions.clone();
    t.options = a.options.clone();
    t.forms = a.forms.clone();
    t.id_scheme = a.id_scheme.clone();
    t.title = a.title.clone();
    t.course = a.course.clone();
    t.term = a.term.clone();
    // A survey keeps nothing: it says how far it is through the pages, never the steps that
    // save a graded exam.
    let lines = progress_lines("surveying", a.quiet);
    let progress = move |p: &Progress| {
        if !matches!(p, Progress::Stage(_)) {
            lines(p)
        }
    };
    report_inputs(&a.inputs)?;
    report_inputs(&a.key_sheet)?;
    let t0 = Instant::now();
    // A sheet the survey cannot read (an own sheet's spec without a cancel mode) is a question
    // of the proposal, which is made from the files alone.
    let survey = match omr_app::survey::survey(&given.survey_request(a.threads), &progress) {
        Ok(s) => Some(s),
        Err(AppError::Definition(e)) => {
            eprintln!("omr: the scans were not surveyed: {e}");
            None
        }
        Err(e) => return Err(e.into()),
    };
    let ms = t0.elapsed().as_secs_f64() * 1e3;
    let p = propose(&given, survey.as_ref(), &Context::new(&a.workspace));
    let asks = p.asks().count();
    if a.json {
        let choice = |c: &omr_app::propose::Choice| json!({"label": c.label, "action": c.action, "cli": cli_choice(&c.action)});
        let issues: Vec<Value> = p
            .issues
            .iter()
            .map(|i| {
                json!({
                    "field": i.field,
                    "level": i.level,
                    "text": i.text,
                    "choices": i.choices.iter().map(choice).collect::<Vec<_>>(),
                })
            })
            .collect();
        let out = json!({
            "survey": survey,
            "survey_ms": ms.round(),
            "proposal": {
                "ready": p.inputs.is_some(),
                "fields": p.fields,
                "issues": issues,
                "folder": p.folder.display().to_string(),
            },
        });
        println!(
            "{}",
            serde_json::to_string_pretty(&out).map_err(|e| AppError::Internal(e.to_string()))?
        );
    } else {
        if let Some(s) = &survey {
            println!(
                "surveyed {} page(s) of {} file(s) in {ms:.0} ms: {} student sheet(s), {} key \
                 sheet(s)",
                s.pages,
                s.files,
                s.booklets,
                s.key_sheets.len()
            );
        }
        for f in &p.fields {
            let mark = match f.state {
                omr_app::propose::FieldState::Ok => " ",
                omr_app::propose::FieldState::Note => "*",
                omr_app::propose::FieldState::Ask => "?",
            };
            println!(
                "{mark} {:<14} {:<24} {}{}",
                f.id.label(),
                if f.value.is_empty() { "—" } else { &f.value },
                f.source.text(),
                if f.detail.is_empty() {
                    String::new()
                } else {
                    format!(" · {}", f.detail)
                }
            );
        }
        for i in p.issues.iter().filter(|i| i.level == Level::Note) {
            println!("note ({}): {}", i.field.label(), i.text);
        }
        for (k, i) in p.asks().enumerate() {
            println!("question {} ({}): {}", k + 1, i.field.label(), i.text);
            for c in &i.choices {
                println!("    {} — {}", c.label, cli_choice(&c.action));
            }
        }
        if asks == 0 {
            println!("ready to grade into {}", p.folder.display());
        }
    }
    if asks > 0 {
        let questions = if asks == 1 { "question" } else { "questions" };
        return Err(usage(format!(
            "{asks} {questions} to answer before grading (see above): answer with --answer, or \
             change the files and survey again"
        )));
    }
    Ok(())
}

fn cmd_grade(g: GradeArgs) -> Result<(), CliError> {
    let operator = actor("operator", &g.operator)?;
    let def = build_def(&g)?;
    if let Some(t) = &g.snapshot_time {
        omr_app::pipeline::check_snapshot_utc(t)?;
    }
    omr_app::keys::export_dir(&g.out)?;
    let proj = g.out.join("project.omrproj");
    if proj.exists() {
        return Err(
            AppError::Input(if proj.join("cache").join("session.json").exists() {
                format!(
                    "{} already holds a graded exam; use a new --out folder (or `omr add --project \
                 {}` to add scans to it)",
                    g.out.display(),
                    shell_arg(&g.out)
                )
            } else {
                format!(
                    "{} holds the start of a grading run that did not finish; delete {} and grade \
                 again",
                    g.out.display(),
                    proj.display()
                )
            })
            .into(),
        );
    }
    // Own sheets name their exam in the page code: a second project for the same exam (its
    // spec and key reused for another sitting) would accept the first one's sheets (SEC-04).
    let own = matches!(def.template, TemplateChoice::Generated(_));
    if own
        && !g.reuse_exam_id
        && let Some(other) = omr_app::keys::exam_claimed_by(&def.exam_id, &proj)
    {
        return Err(AppError::Definition(format!(
            "the sheets of exam {} were already graded into {}: add these scans to that exam \
             (`omr add --project {}`), or render new sheets from a spec without a key for a new \
             exam (`omr sheet render`). Pass --reuse-exam-id only to grade the same exam again \
             on purpose, or one version alone when the sheets of two versions have the same \
             numbers",
            def.exam_id,
            other.display(),
            shell_arg(&other)
        ))
        .into());
    }
    let opts = GradeOptions {
        threads: g.threads,
        project_dir: Some(proj),
        snapshot_utc: g.snapshot_time.clone(),
        operator,
        max_pages: None,
        cancel: Default::default(),
    };
    let progress = progress_lines("grading", g.quiet);
    report_inputs(&g.inputs)?;
    report_inputs(&g.key_sheet)?;
    let t0 = Instant::now();
    let mut p =
        ExamProject::grade_with_key_sheets(&def, &g.inputs, &g.key_sheet, &opts, &progress)?;
    // The exam is saved: its sheets are claimed for it at once. A claim that cannot be recorded
    // stops nothing (the exam is still exported and closed), and is said.
    let claimed = if own {
        omr_app::keys::claim_exam(&def.exam_id, &g.out.join("project.omrproj"))
    } else {
        Ok(())
    };
    let sum = match p.export(&g.out) {
        Ok(sum) => sum,
        Err(e) => {
            if let Err(c) = claimed {
                eprintln!("omr: {}", not_claimed(&g.out, c));
            }
            return Err(not_exported(p, "the graded exam", &g.out, e).into());
        }
    };
    let s = &p.session;
    let t = &s.timings;
    let q_total: usize = s.booklets.iter().map(|b| b.questions.len()).sum();
    let q_auto: usize = s
        .booklets
        .iter()
        .flat_map(|b| &b.questions)
        .filter(|q| q.status == omr_app::model::ResponseStatus::Auto)
        .count();
    println!(
        "{} page(s) → {} booklet(s); {q_auto}/{q_total} answers auto-accepted (AR {:.2} %); {} open review item(s)",
        s.pages.len(),
        s.booklets.len(),
        if q_total == 0 {
            0.0
        } else {
            100.0 * (q_total - q_auto) as f64 / q_total as f64
        },
        p.queue(None).len()
    );
    println!(
        "wall {:.0} ms (pages {:.0} ms, {:.1} pages/s at {} thread(s)); first result {:.0} ms",
        t0.elapsed().as_secs_f64() * 1e3,
        t.page_stage_ms,
        if t.page_stage_ms > 0.0 {
            t.pages as f64 / (t.page_stage_ms / 1e3)
        } else {
            0.0
        },
        t.threads,
        t.first_result_ms
    );
    print_key_sheets(&p, &g.out);
    match s.release_blocked() {
        Some(why) if s.key_unconfirmed() => println!(
            "release blocked: {why}; next: open {} and run omr key confirm --project {}",
            g.out.join(omr_app::keysheet::SUMMARY_FILE).display(),
            shell_arg(&g.out)
        ),
        Some(why) => println!(
            "release blocked: {why}; next: omr review list --project {}",
            shell_arg(&g.out)
        ),
        None => println!(
            "ready to release: omr release --project {}",
            shell_arg(&g.out)
        ),
    }
    print_page_problems(&p);
    println!("wrote {} file(s) to {}", sum.files.len(), g.out.display());
    if let Some(read) = to_read(&sum.files) {
        println!("{read}");
    }
    p.close()?;
    Ok(claimed.map_err(|e| not_claimed(&g.out, e))?)
}

/// The key sheets of an exam: how many, which versions, what waits for the instructor (the
/// key itself is in the summary page, not on the terminal). A refusal or a note names a sheet
/// by its file and page, and the refusal of a sheet without a marker quotes its student-number
/// grid as read: student numbers are masked as `review list` masks them, so a student's sheet
/// given as a key sheet, or a file saved under a student number, never shows the number.
fn print_key_sheets(p: &ExamProject, out: &Path) {
    let Some(sum) = p.key_sheet_summary(false) else {
        return;
    };
    let ks = &p.session.key_sheets;
    println!(
        "key sheets: {} ({} named, {} found in the stack); taken out of the students",
        ks.sheets.len(),
        ks.sheets.iter().filter(|k| k.declared).count(),
        ks.sheets.iter().filter(|k| !k.declared).count()
    );
    for v in &sum.versions {
        let state = match (&v.confirmed, v.open) {
            (Some((by, at)), _) => format!("confirmed by {by} at {at}"),
            (None, 0) => "every row read; NOT CONFIRMED".into(),
            (None, n) => format!(
                "NOT CONFIRMED; {n} row(s) need your decision (questions {})",
                v.rows
                    .iter()
                    .filter(|r| r.status.open())
                    .map(|r| r.question.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        };
        println!(
            "  version {}: {} questions, {state}",
            v.version,
            v.rows.len()
        );
    }
    for k in &sum.unusable {
        println!(
            "  NOT USED: {}",
            omr_app::export::mask_numbers(k.refusal.as_deref().unwrap_or("version unknown"))
        );
    }
    for n in &sum.notes {
        println!("  note: {}", omr_app::export::mask_numbers(n));
    }
    if sum.pending {
        println!(
            "  nothing is scored until you confirm the key: check {}, then omr key confirm \
             --project {}",
            out.join(omr_app::keysheet::SUMMARY_FILE).display(),
            shell_arg(out)
        );
    }
}

/// Pages held out of grading (capture, registration, foreign sheets), each with its file, the
/// reason and what to do (R10). Student numbers are masked as `review list` masks them: a file
/// named by a student number never shows it.
fn print_page_problems(p: &ExamProject) {
    let items: Vec<_> = p
        .queue(Some(Lane::Capture))
        .into_iter()
        .filter(|i| i.page.is_some())
        .collect();
    if items.is_empty() {
        return;
    }
    println!(
        "{} page(s) not graded (omr review list --lane capture):",
        items.len()
    );
    for it in items.iter().take(20) {
        println!(
            "  {} {}: {}",
            it.code,
            format!("{:?}", it.severity).to_uppercase(),
            omr_app::export::mask_numbers(&it.detail)
        );
    }
    if items.len() > 20 {
        println!("  … and {} more", items.len() - 20);
    }
}

fn cmd_review(cmd: ReviewCmd) -> Result<(), CliError> {
    match cmd {
        ReviewCmd::List {
            project,
            lane,
            json: as_json,
            crops,
            reveal,
        } => {
            let mut p = ExamProject::open(&project_dir(&project), "principal:viewer")?;
            let lane = match lane.as_deref() {
                None => None,
                Some(l) => Some(Lane::parse(l).ok_or_else(|| {
                    usage(format!(
                        "--lane {l}: use marks, identity, capture or scoring"
                    ))
                })?),
            };
            let ids: Vec<u64> = p.queue(lane).iter().map(|i| i.id).collect();
            if let Some(dir) = &crops {
                let s = p.export_crops(dir, &ids)?;
                eprintln!(
                    "exported {} crop(s) and a signed manifest to {} (Restricted: keep them on \
                     university devices)",
                    s.files.len() - 1,
                    dir.display()
                );
            }
            if reveal {
                p.record_reveal("review-list", ids.len())?;
            }
            let shown = |t: String| {
                if reveal {
                    t
                } else {
                    omr_app::export::mask_numbers(&t)
                }
            };
            let items = p.queue(lane);
            if as_json {
                let mut v = omr_app::export::review_json(&p);
                if !reveal {
                    omr_app::export::mask_json(&mut v);
                }
                println!(
                    "{}",
                    serde_json::to_string_pretty(&v)
                        .map_err(|e| AppError::Internal(e.to_string()))?
                );
            } else {
                let labels = p.session.definition.option_labels();
                if p.session.key_unconfirmed() {
                    println!(
                        "HOLD SCO-003 BLOCKER: the key read from the key sheets is not \
                         confirmed; nothing is scored. Check the key summary (omr key summary \
                         --project {}), then omr key confirm --project {}",
                        shell_arg(&project),
                        shell_arg(&project)
                    );
                }
                println!("{} open item(s)", items.len());
                for it in items {
                    let b = it.booklet.map(|b| &p.session.booklets[b]);
                    println!(
                        "{:>5}  {:<8} {:<7} {:<8} {:<16} {:<12} {:<10} {}",
                        it.id,
                        it.lane.label(),
                        it.code,
                        format!("{:?}", it.severity).to_uppercase(),
                        it.sub_reason.clone().unwrap_or_default(),
                        b.map_or_else(String::new, |b| b.label()),
                        it.question
                            .map_or_else(String::new, |q| format!("Q{}", q + 1)),
                        shown(it.suggestion.as_ref().map_or_else(String::new, |d| format!(
                            "{} {}",
                            if p.session.asked_again(it) {
                                "decided"
                            } else {
                                "suggest"
                            },
                            d.text(&labels, &p.session.definition.forms)
                        )))
                    );
                    // Page-level items carry the file, the reason and what to do (R10); a
                    // decision asked about again says why.
                    if it.kind == omr_app::ItemKind::Notice && it.page.is_some()
                        || it.code == "SYS-032"
                    {
                        println!("       {}", shown(it.detail.clone()));
                    }
                }
            }
            // The reveal and the crops are recorded: closing signs them into a checkpoint.
            if reveal || crops.is_some() {
                p.close()?;
            }
            Ok(())
        }
        ReviewCmd::Resolve {
            project,
            item,
            decision,
            group,
            defer,
            escalate,
            rescan,
            undo,
            reason,
            note,
            reviewer,
            no_export,
        } => {
            let reviewer = actor("reviewer", &reviewer)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &reviewer)?;
            p.set_actor(&reviewer, "Reviewer");
            let reason = reason_of(reason.as_deref(), note.as_deref());
            if undo {
                match p.undo()? {
                    Some(id) if p.session.review.item(id).is_some_and(|i| i.is_open()) => {
                        println!("undid the latest event; item {id} re-opened");
                    }
                    Some(id) => println!(
                        "undid the latest event; the key has changed since, so item {id} is not \
                         open now"
                    ),
                    None => println!("nothing to undo"),
                }
            } else {
                let id = item.ok_or_else(|| usage("--item ID is required"))?;
                let def = &p.session.definition;
                let action = if defer {
                    Action::Defer
                } else if escalate {
                    Action::Escalate
                } else if rescan {
                    Action::AddToRescan
                } else {
                    let d = decision.as_deref().ok_or_else(|| {
                        usage("give --decision, --defer, --escalate, --rescan or --undo")
                    })?;
                    let d = Decision::parse(d, def.options, &def.forms).ok_or_else(|| {
                        usage(format!(
                            "--decision {d}: use a letter (A, B…), blank, multi:A+C, unreadable, \
                             student:ID, not-on-roster, form:B, ack or void"
                        ))
                    })?;
                    if group {
                        Action::ApplyToGroup { decision: d }
                    } else {
                        Action::Resolve {
                            decision: d,
                            accepted_suggestion: false,
                            note: String::new(),
                        }
                    }
                };
                let out = p.apply_with_reason(id, action, reason)?;
                println!(
                    "recorded; affected {:?}; next {}",
                    out.affected,
                    out.next.map_or("none".into(), |n| n.to_string())
                );
            }
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            println!("{} open item(s) remain", p.queue(None).len());
            Ok(p.close()?)
        }
    }
}

/// Re-exports a project into the folder that holds its package, after a change that is saved by
/// then: when the files cannot be written, the exam is closed even so ([`not_exported`]).
/// `project` is the exam as the command was given it.
fn reexport(mut p: ExamProject, dir: &Path, project: &Path) -> Result<ExamProject, AppError> {
    let out = dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| dir.to_path_buf());
    match p.export(&out) {
        Ok(s) => {
            println!("re-exported {} file(s) to {}", s.files.len(), out.display());
            print_removed(&s.removed);
            if let Some(read) = to_read(&s.files) {
                println!("{read}");
            }
            Ok(p)
        }
        Err(e) => Err(not_exported(p, "the change", project, e)),
    }
}

/// Names the files of an earlier export that an export removed: those it does not write again
/// (the exports of a key since replaced, for one), which nobody had changed since.
fn print_removed(removed: &[String]) {
    if !removed.is_empty() {
        println!(
            "removed {} file(s) of an earlier export that this one does not write again: {}",
            removed.len(),
            removed.join(", ")
        );
    }
}

/// The error of result files that could not be written after `what` was saved: the exam is
/// closed even so, and the operator is told that `what` is kept, so that the command is not run
/// again to make it twice, and how to write the files once the cause (the error) is fixed.
fn not_exported(p: ExamProject, what: &str, project: &Path, e: AppError) -> AppError {
    // What was saved stays saved if closing fails too: the error to fix is the export's.
    let _ = p.close();
    eprintln!(
        "omr: {what} is saved; only the result files were not written. Fix the cause below, then \
         run: omr export --project {}",
        shell_arg(project)
    );
    e
}

/// The error of a graded exam's claim on this computer (`omr_app::keys::claim_exam`) that could
/// not be recorded: the exam is kept even so, and the operator is told that it is saved, so that
/// it is not graded again, and that its sheets would not be refused if graded into another
/// folder.
fn not_claimed(out: &Path, e: AppError) -> AppError {
    eprintln!(
        "omr: the graded exam is saved, but this computer could not record that its sheets were \
         graded into {}, so grading them into another folder would not be refused. Fix the cause \
         below",
        out.display()
    );
    e
}

/// Where the exam's latest saved snapshot stands in its audit log (`None`: none is recorded, or
/// the exam is not open for writing): a command that saved the exam moved it on.
fn saved_at(p: &ExamProject) -> Option<i64> {
    p.store()?.snapshot_binding().ok().flatten().map(|b| b.seq)
}

/// The error of scans or key sheets (`what`: "the scans") added and saved after which the rest
/// failed (`e`, e.g. this computer's copy of the exam's checkpoint that could not be kept): the
/// exam is closed even so, and the operator is told what was added and saved, so that the scans
/// or key sheets are not added a second time, and how to write the result files once the cause is
/// fixed. `booklets` were the exam's before.
fn added_and_saved(
    p: ExamProject,
    what: &str,
    booklets: usize,
    project: &Path,
    e: AppError,
) -> AppError {
    let batch = p
        .store()
        .map(|s| s.batch_id().to_string())
        .unwrap_or_default();
    let (after, open) = (p.session.booklets.len(), p.queue(None).len());
    // What was saved stays saved if closing fails too: the error to fix is the one given.
    let _ = p.close();
    eprintln!(
        "omr: {what} are added and saved as {batch} (booklets {booklets} → {after}, {open} open \
         item(s)), but the result files were not written. Fix the cause below, then run: omr \
         export --project {}",
        shell_arg(project)
    );
    e
}

/// Scans or key sheets (`what`: "the scans") added to the exam `p` by `add`, which saves the exam
/// with them: the exam, and what `add` reports. An error after the exam was saved with them (its
/// saved state moved on: [`saved_at`]) is [`added_and_saved`]'s.
fn add_to<T>(
    mut p: ExamProject,
    what: &str,
    project: &Path,
    add: impl FnOnce(&mut ExamProject) -> Result<T, AppError>,
) -> Result<(ExamProject, T), AppError> {
    let (saved, booklets) = (saved_at(&p), p.session.booklets.len());
    match add(&mut p) {
        Ok(r) => Ok((p, r)),
        // Saved with them: only what follows the save failed.
        Err(e) if saved_at(&p).is_some_and(|s| saved != Some(s)) => {
            Err(added_and_saved(p, what, booklets, project, e))
        }
        Err(e) => Err(e),
    }
}

fn cmd_add(a: AddArgs) -> Result<(), CliError> {
    let operator = actor("operator", &a.operator)?;
    if let Some(t) = &a.snapshot_time {
        omr_app::pipeline::check_snapshot_utc(t)?;
    }
    let dir = project_dir(&a.project);
    let mut p = ExamProject::open(&dir, &operator)?;
    p.set_actor(&operator, "Instructor");
    let opts = GradeOptions {
        threads: a.threads,
        project_dir: None,
        snapshot_utc: a.snapshot_time.clone(),
        operator,
        max_pages: None,
        cancel: Default::default(),
    };
    report_inputs(&a.inputs)?;
    let (mut p, r) = add_to(p, "the scans", &a.project, |p| {
        p.add_scans(
            &a.inputs,
            &opts,
            &progress_lines("grading the exam again:", a.quiet),
        )
    })?;
    println!(
        "{}: {} file(s), {} new page(s), {} already imported (CAP-011); booklets {} → {}; \
         {} review decision(s) carried over, {} conflict(s) (SYS-032) queued",
        r.batch,
        r.files,
        r.new_pages,
        r.duplicates,
        r.booklets_before,
        r.booklets_after,
        r.carried_over,
        r.conflicts
    );
    println!("{} open item(s)", p.queue(None).len());
    if !a.no_export {
        p = reexport(p, &dir, &a.project)?;
    }
    if let Some(why) = p.session.release_blocked() {
        println!("release blocked: {why}");
    }
    print_page_problems(&p);
    Ok(p.close()?)
}

fn cmd_release(
    project: &Path,
    reason: Option<&str>,
    note: Option<&str>,
    operator: &str,
) -> Result<(), CliError> {
    let operator = &actor("operator", operator)?;
    let dir = project_dir(project);
    let mut p = ExamProject::open(&dir, operator)?;
    p.set_actor(operator, "Instructor");
    p.release(reason_of(reason, note))?;
    let r = p
        .session
        .release
        .clone()
        .ok_or_else(|| AppError::Internal("release not recorded".into()))?;
    println!(
        "released: score run {}…, key version {}, results SHA-384 {}…",
        &r.score_run[..16.min(r.score_run.len())],
        r.key_version,
        &r.results_sha384[..16]
    );
    p = reexport(p, &dir, project)?;
    let out = dir.parent().map(Path::to_path_buf).unwrap_or_default();
    if out.join(omr_app::export::BLACKBOARD_FILE).exists() {
        println!(
            "Blackboard upload: {}",
            out.join(omr_app::export::BLACKBOARD_FILE).display()
        );
    } else {
        println!("no Blackboard upload: it needs a roster (rosterless exams are never pushed)");
    }
    let absent = p.absent_students().len();
    if absent > 0 {
        println!("{absent} roster student(s) handed in no sheet: listed as absent in results.csv");
    }
    Ok(p.close()?)
}

fn cmd_export(project: &Path, out: Option<&Path>, column: Option<&str>) -> Result<(), AppError> {
    let dir = project_dir(project);
    let mut p = ExamProject::open(&dir, "principal:operator")?;
    let out = match out {
        Some(o) => o.to_path_buf(),
        None => dir
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| dir.clone()),
    };
    let s = p.export(&out)?;
    println!("exported {} file(s) to {}", s.files.len(), out.display());
    print_removed(&s.removed);
    if let Some(read) = to_read(&s.files) {
        println!("{read}");
    }
    if let Some(c) = column {
        // Its own file: the manifest of `export` lists the new-column upload.
        let f = out.join(format!(
            "blackboard_grade_center-column-{}.csv",
            c.trim().trim_start_matches('|')
        ));
        p.export_blackboard(&f, Some(c))?;
        println!("Blackboard upload for column {c}: {}", f.display());
    } else if !s
        .files
        .iter()
        .any(|f| f == omr_app::export::BLACKBOARD_FILE)
    {
        println!(
            "no Blackboard upload: it needs released results (omr release --project {}), a \
             supplied key (not inferred), a roster and a score run",
            shell_arg(project)
        );
    }
    p.close()
}

/// The line naming the files of an export to open to read or print: Excel opens a CSV without
/// the leading zeros of student numbers, and on some systems garbles its Arabic. `None` for an
/// exam not scored yet (no results to read).
fn to_read(files: &[String]) -> Option<String> {
    let named: Vec<&str> = [("results", ".xlsx"), ("report", ".html")]
        .iter()
        .filter_map(|(start, end)| {
            files
                .iter()
                .find(|f| f.starts_with(start) && f.ends_with(end))
                .map(String::as_str)
        })
        .collect();
    (!named.is_empty()).then(|| {
        format!(
            "to read or print: {} (the .csv files are for other programs)",
            named.join(", ")
        )
    })
}

/// `A`, `A and B`, `A, B and C`.
fn and_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// `--answer` values: `7=B` or `A:7=B` (version named), resolved against the versions read
/// from key sheets and `--version`. With no version named and none waiting, there is no row
/// to decide: the confirmation refuses before it reads one, saying why (the key is confirmed
/// already, the exam has no key sheets, or one cannot be read).
fn parse_answers(
    p: &ExamProject,
    version: Option<usize>,
    answers: &[String],
) -> Result<Vec<omr_app::model::KeyRowDecision>, CliError> {
    let forms = &p.session.definition.forms;
    let ks = &p.session.key_sheets;
    let waiting: Vec<usize> = ks
        .forms()
        .into_iter()
        .filter(|f| !ks.is_confirmed(*f))
        .collect();
    if version.is_none() && waiting.is_empty() {
        return Ok(Vec::new());
    }
    let find = |v: &str| {
        forms
            .iter()
            .position(|x| x.eq_ignore_ascii_case(v.trim()))
            .ok_or_else(|| {
                usage(format!(
                    "version {v}: the exam's versions are {}",
                    forms.join(", ")
                ))
            })
    };
    answers
        .iter()
        .map(|a| {
            let (lhs, answer) = a.split_once('=').ok_or_else(|| {
                usage(format!(
                    "--answer {a}: write QUESTION=ANSWER, e.g. 7=B, 7=A|C or 7=*"
                ))
            })?;
            let (form, q) = match lhs.split_once(':') {
                Some((v, q)) => (find(v)?, q),
                None => match (version, waiting.as_slice()) {
                    (Some(v), _) => (v, lhs),
                    (None, [only]) => (*only, lhs),
                    (None, several) => {
                        let names: Vec<&str> = several
                            .iter()
                            .map(|&f| forms.get(f).map_or("?", String::as_str))
                            .collect();
                        let first = names.first().copied().unwrap_or("A");
                        return Err(usage(format!(
                            "--answer {a}: versions {} wait for confirmation; name one \
                             ({first}:{a}) or pass --version {first}",
                            and_list(&names)
                        )));
                    }
                },
            };
            let question: usize = q
                .trim()
                .trim_start_matches(['Q', 'q'])
                .parse()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or_else(|| usage(format!("--answer {a}: {q} is not a question number")))?;
            Ok(omr_app::model::KeyRowDecision {
                form,
                question: question - 1,
                answer: answer.trim().to_string(),
            })
        })
        .collect()
}

fn cmd_key(cmd: KeyCmd) -> Result<(), CliError> {
    match cmd {
        KeyCmd::Read {
            inputs,
            exam: e,
            out,
            threads,
        } => {
            let mut def = definition(&e, None)?;
            def.validate()?;
            omr_app::keys::export_dir(&out)?;
            report_inputs(&inputs)?;
            let p = omr_app::keysheet::read_key_sheets(&def, &inputs, threads)?;
            let sum = p.key_sheet_summary(true).ok_or_else(|| {
                AppError::Input("no sheet could be read from the key-sheet files".into())
            })?;
            def = p.session.definition.clone();
            let csv = p.key_sheet_csv();
            // A read without a key names no command to grade with it.
            let next = match csv {
                Some(_) => format!(
                    "omr grade <scans> --template … --questions {} --key {}",
                    def.questions,
                    shell_arg(&out.join("key.csv"))
                ),
                None => String::new(),
            };
            let html = omr_app::keysheet::summary_html(&sum, &next);
            // The key file of an earlier read is taken away first, and this read's is written
            // after its summary, so that a key file never stands beside a summary that is not
            // its own, even when the run stops between the two. A summary that cannot be written
            // leaves the folder as it was: the key file taken away is put back.
            let key_file = out.join("key.csv");
            let earlier = match std::fs::read(&key_file) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(e) => return Err(io_at(&key_file, e).into()),
            };
            if earlier.is_some() {
                std::fs::remove_file(&key_file).map_err(|e| io_at(&key_file, e))?;
            }
            if let Err(e) = write_private(&out.join("key_summary.html"), html.as_bytes()) {
                if let Some(b) = &earlier
                    && let Err(r) = omr_app::keys::write_private(&key_file, b)
                {
                    eprintln!(
                        "omr: {}: the key file of an earlier read was taken away and could not be \
                         put back ({}). Fix the cause below, then run this read again",
                        key_file.display(),
                        io_words(&r)
                    );
                }
                return Err(e.into());
            }
            let mut problems = Vec::new();
            for v in &sum.versions {
                println!(
                    "version {}: {} key sheet(s), {} questions, {} row(s) need your decision",
                    v.version,
                    v.sheets.len(),
                    v.rows.len(),
                    v.open
                );
                if v.open > 0 {
                    problems.push(format!(
                        "version {}: questions {} need your decision",
                        v.version,
                        v.rows
                            .iter()
                            .filter(|r| r.status.open())
                            .map(|r| r.question.to_string())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                }
            }
            // Masked as `review list` masks it, here and in the closing error: the refusal
            // names the file and quotes the student-number grid as read.
            for k in &sum.unusable {
                let why = omr_app::export::mask_numbers(k.refusal.as_deref().unwrap_or_default());
                println!("NOT USED: {why}");
                problems.push(why);
            }
            let missing: Vec<&String> = def
                .forms
                .iter()
                .filter(|f| !sum.versions.iter().any(|v| &v.version == *f))
                .collect();
            if !missing.is_empty() && !sum.versions.is_empty() {
                println!(
                    "no key sheet read for version(s) {}",
                    missing
                        .iter()
                        .map(|s| s.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                );
            }
            match csv {
                Some(csv) => {
                    write_private(&out.join("key.csv"), csv.as_bytes())?;
                    println!(
                        "wrote {} and {}: check every row of the summary before grading with \
                         --key",
                        out.join("key.csv").display(),
                        out.join("key_summary.html").display()
                    );
                    println!(
                        "this is a preview, not an audited confirmation: no exam stores these \
                         sheets or records your confirmation. To make them an exam's key with \
                         their originals kept, grade with --key-sheet FILE, or add them to a \
                         graded exam: omr key replace --project <exam> --from-key-sheets FILE…, \
                         then omr key confirm"
                    );
                }
                None => println!(
                    "wrote {}; no key.csv: no key sheet could be read{}",
                    out.join("key_summary.html").display(),
                    if earlier.is_some() {
                        " (the key.csv of an earlier read is taken away)"
                    } else {
                        ""
                    }
                ),
            }
            if problems.is_empty() {
                Ok(())
            } else {
                Err(AppError::Scoring(format!(
                    "the key is not complete: {}; see {}",
                    problems.join("; "),
                    out.join("key_summary.html").display()
                ))
                .into())
            }
        }
        KeyCmd::Summary { project, out } => {
            let dir = project_dir(&project);
            let p = ExamProject::open(&dir, "principal:viewer")?;
            let sum = p.key_sheet_summary(true).ok_or_else(|| {
                AppError::NotFound(
                    "this exam has no key sheets (grade with --key-sheet FILE, or bubble the \
                     key sheet's student number all 0 and its version)"
                        .into(),
                )
            })?;
            let exam_dir = dir.parent().map(Path::to_path_buf).unwrap_or_default();
            let f = out.unwrap_or_else(|| exam_dir.join(omr_app::keysheet::SUMMARY_FILE));
            if let Some(parent) = f.parent().filter(|d| !d.as_os_str().is_empty()) {
                omr_app::keys::export_dir(parent)?;
            }
            let html = omr_app::keysheet::summary_html(
                &sum,
                &format!("omr key confirm --project {}", shell_arg(&project)),
            );
            write_private(&f, html.as_bytes())?;
            print_key_sheets(&p, &exam_dir);
            println!("wrote {}", f.display());
            Ok(p.close()?)
        }
        KeyCmd::Confirm {
            project,
            version,
            answer,
            reason,
            note,
            operator,
            no_export,
        } => {
            let operator = actor("operator", &operator)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            p.set_actor(&operator, "Instructor");
            let forms = p.session.definition.forms.clone();
            let v = match &version {
                None => None,
                Some(v) => Some(
                    forms
                        .iter()
                        .position(|x| x.eq_ignore_ascii_case(v.trim()))
                        .ok_or_else(|| {
                            usage(format!(
                                "--version {v}: the exam's versions are {}",
                                forms.join(", ")
                            ))
                        })?,
                ),
            };
            let decisions = parse_answers(&p, v, &answer)?;
            // A refusal that names the key sheets holding the run is masked as `review list`
            // masks it: their texts name each file and quote its student-number grid as read.
            let r = p
                .confirm_key_sheets(v, decisions, reason_of(reason.as_deref(), note.as_deref()))
                .map_err(|e| match e {
                    AppError::Review(m) => AppError::Review(omr_app::export::mask_numbers(&m)),
                    e => e,
                })?;
            println!("confirmed the key of version(s) {}", r.confirmed.join(", "));
            for w in &r.warnings {
                println!("  warning: {w}");
            }
            match r.key_version {
                Some(k) => println!(
                    "key version {k} published (source: key sheets, confirmed by {operator}); the \
                     exam was scored"
                ),
                None if !r.waiting.is_empty() => println!(
                    "still waiting: version(s) {}; nothing is scored until every key sheet is \
                     confirmed",
                    r.waiting.join(", ")
                ),
                None => {
                    println!("the run stays held: a key sheet could not be read (omr key summary)")
                }
            }
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            match p.session.release_blocked() {
                Some(why) => println!(
                    "release blocked: {why}; next: omr review list --project {}",
                    shell_arg(&project)
                ),
                None => println!(
                    "ready to release: omr release --project {}",
                    shell_arg(&project)
                ),
            }
            Ok(p.close()?)
        }
        KeyCmd::Replace {
            project,
            key,
            from_key_sheets,
            reason,
            note,
            operator,
            no_export,
            quiet,
        } => {
            let operator = actor("operator", &operator)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            p.set_actor(&operator, "Instructor");
            if !from_key_sheets.is_empty() {
                // The audited path (§10.1): the key sheets are stored with the scans, the run
                // is held, and `omr key confirm` publishes the key naming them.
                let opts = GradeOptions {
                    threads: 0,
                    project_dir: None,
                    snapshot_utc: None,
                    operator: operator.clone(),
                    max_pages: None,
                    cancel: Default::default(),
                };
                report_inputs(&from_key_sheets)?;
                let (mut p, r) = add_to(p, "the key sheets", &project, |p| {
                    p.add_key_sheets(
                        &from_key_sheets,
                        &opts,
                        &progress_lines("grading the exam again:", quiet),
                    )
                })?;
                println!(
                    "{}: {} key-sheet file(s) added to the exam (their originals are stored with \
                     the scans)",
                    r.batch, r.files
                );
                let out = dir
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| dir.clone());
                if !no_export {
                    p = reexport(p, &dir, &project)?;
                }
                print_key_sheets(&p, &out);
                return Ok(p.close()?);
            }
            let key = key.ok_or_else(|| usage("give --key FILE or --from-key-sheets FILE…"))?;
            let def = &p.session.definition;
            let k = exam::read_key_file_full(
                &read_file(&key)?,
                &def.forms,
                def.questions,
                def.options,
            )?;
            if let Some(w) = k.ignored_warning(def.questions) {
                eprintln!("warning: {w}");
            }
            let points =
                (k.points.all.is_some() || !k.points.per_form.is_empty()).then_some(&k.points);
            p.replace_key_points(
                k.forms,
                points,
                reason_of(reason.as_deref(), note.as_deref()),
            )?;
            let k = p.session.key.as_ref().map_or(0, |k| k.version);
            println!("key version {k} in force; the exam was rescored");
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            if let Some(why) = p.session.release_blocked() {
                println!("release blocked: {why}");
            }
            Ok(p.close()?)
        }
        KeyCmd::Set {
            project,
            form,
            question,
            answer,
            reason,
            note,
            operator,
            no_export,
        } => {
            let operator = actor("operator", &operator)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            p.set_actor(&operator, "Instructor");
            let forms = &p.session.definition.forms;
            let f = match &form {
                None => 0,
                Some(f) => forms
                    .iter()
                    .position(|x| x.eq_ignore_ascii_case(f.trim()))
                    .ok_or_else(|| {
                        usage(format!(
                            "--form {f}: the exam's forms are {}",
                            forms.join(", ")
                        ))
                    })?,
            };
            let n = p.session.definition.questions;
            if question == 0 || question > u32::from(n) {
                return Err(AppError::NotFound(format!(
                    "question {question}: this exam has questions 1 to {n}"
                ))
                .into());
            }
            p.set_key_with_reason(
                f,
                question,
                &answer,
                reason_of(reason.as_deref(), note.as_deref()),
            )?;
            let k = p.session.key.as_ref().map_or(0, |k| k.version);
            println!("key version {k} in force; the exam was rescored");
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            Ok(p.close()?)
        }
    }
}

fn cmd_bench(b: BenchArgs) -> Result<(), CliError> {
    let def = {
        let mut d = definition(&b.exam, None)?;
        d.key = KeySource::Inferred;
        d.validate()?;
        d
    };
    report_inputs(&b.corpus)?;
    let paths = omr_app::ingest::collect_paths(&b.corpus)?;
    let sources: Vec<omr_app::ingest::SourceFile> = paths
        .iter()
        .map(|p| {
            omr_app::ingest::SourceFile::read(p)
                .map_err(|e| AppError::Input(format!("{}: {e}", p.display())))
        })
        .collect::<Result<_, _>>()?;
    let mut runs = Vec::new();
    for &t in &b.threads {
        let pool = omr_app::pipeline::pool(t)?;
        let mut best: Option<(f64, f64, usize)> = None;
        for _ in 0..b.repeat.max(1) {
            // Core: decode + page stage + batch stage (recognition only).
            let t0 = Instant::now();
            let (pages, _, _) = omr_app::pipeline::recognize_only(&def, &sources, &pool)?;
            let core = t0.elapsed().as_secs_f64();
            // Full pipeline in memory (identity, inference, scoring, queue; no store).
            let t1 = Instant::now();
            let srcs = sources.iter().cloned().map(Ok).collect();
            let g = omr_app::pipeline::grade_sources(
                &def,
                srcs,
                &GradeOptions::default(),
                &pool,
                Instant::now(),
                &|_| {},
            )?;
            let full = t1.elapsed().as_secs_f64();
            drop(g);
            if best.is_none_or(|(c, _, _)| core < c) {
                best = Some((core, full, pages));
            }
        }
        let (core, full, pages) = best.expect("at least one run");
        println!(
            "{t} thread(s): {pages} pages · recognition {:.2} s = {:.1} pages/s · full pipeline (no store) {:.2} s = {:.1} pages/s",
            core,
            pages as f64 / core,
            full,
            pages as f64 / full
        );
        runs.push(json!({
            "threads": t, "pages": pages,
            "recognition_s": core, "recognition_pages_per_s": pages as f64 / core,
            "pipeline_s": full, "pipeline_pages_per_s": pages as f64 / full,
        }));
    }
    // Time to first result: the first `--first` sheets end to end (store + exports).
    let scratch = &b.scratch;
    std::fs::create_dir_all(scratch).map_err(|e| io_at(scratch, e))?;
    let first_dir = scratch.join(format!("ttfr-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&first_dir);
    std::fs::create_dir_all(&first_dir).map_err(|e| io_at(&first_dir, e))?;
    // The run spools copies of the originals: removed on every exit path, errors included.
    struct RemoveOnDrop(PathBuf);
    impl Drop for RemoveOnDrop {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = RemoveOnDrop(first_dir.clone());
    let maxt = b.threads.iter().copied().max().unwrap_or(0);
    let pool = omr_app::pipeline::pool(maxt)?;
    let t0 = Instant::now();
    let opts = GradeOptions {
        threads: maxt,
        project_dir: Some(first_dir.join("project.omrproj")),
        snapshot_utc: Some("2026-10-16T00:00:00Z".into()),
        operator: "principal:bench".into(),
        max_pages: Some(b.first),
        cancel: Default::default(),
    };
    let srcs = sources.iter().cloned().map(Ok).collect();
    let g = omr_app::pipeline::grade_sources(&def, srcs, &opts, &pool, t0, &|_| {})?;
    let first_page_ms = g.session.timings.first_result_ms;
    let mut p = ExamProject::from_graded(g);
    p.export(&first_dir)?;
    let ttfr = t0.elapsed().as_secs_f64();
    let sheets = p.session.pages.len();
    p.close()?;
    println!(
        "time to first result: {sheets} sheets end to end (store + exports) in {ttfr:.2} s at {maxt} thread(s); first provisional page after {first_page_ms:.0} ms"
    );
    let report = json!({
        "corpus_files": sources.len(),
        "template": def.template.id(),
        "questions": def.questions,
        "runs": runs,
        "ttfr": {"sheets": sheets, "seconds": ttfr, "threads": maxt, "first_page_ms": first_page_ms},
    });
    if let Some(o) = &b.out {
        std::fs::write(
            o,
            serde_json::to_vec_pretty(&report).map_err(|e| AppError::Internal(e.to_string()))?,
        )
        .map_err(|e| io_at(o, e))?;
    }
    Ok(())
}

fn cmd_import(cmd: ImportCmd) -> Result<(), CliError> {
    match cmd {
        ImportCmd::Remark {
            workbooks,
            out,
            points,
            dry_run,
        } => {
            let (_, imp) = omr_app::remark::import_files(&workbooks, points.as_deref())?;
            print!("{}", imp.summary());
            if dry_run {
                println!("dry run: nothing written");
                return Ok(());
            }
            let out = out.ok_or_else(|| usage("give --out DIR (or --dry-run)"))?;
            let written = imp.write(&out)?;
            for f in &written.files {
                println!("wrote {}", f.display());
            }
            if let Some(f) = &written.removed {
                println!(
                    "removed {}, written by an earlier import: this import has no learning \
                     objectives",
                    f.display()
                );
            }
            let clo = written
                .files
                .iter()
                .find(|f| f.ends_with("clo.csv"))
                .map(|f| format!(" --clo {}", shell_arg(f)))
                .unwrap_or_default();
            println!(
                "the key is exam-confidential and the CLO mappings need review; next: omr grade \
                 <scans> --template iau-ccsit-v1 --questions {} --key {}{clo} --out <exam folder>",
                imp.questions,
                shell_arg(&out.join("key.csv"))
            );
            Ok(())
        }
    }
}

fn cmd_clo(cmd: CloCmd) -> Result<(), CliError> {
    match cmd {
        CloCmd::Approve {
            project,
            approver,
            note,
            operator,
            no_export,
        } => {
            let operator = actor("operator", &operator)?;
            let approver = actor("approver", &approver)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            p.set_actor(&operator, "Coordinator");
            let n = p.approve_mappings(&approver, &note)?;
            println!(
                "approved {n} imported CLO mapping row(s) as {approver} (recorded: \
                 MappingApproved); the TP-154 tables leave the draft watermark"
            );
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            Ok(p.close()?)
        }
        CloCmd::Replace {
            project,
            clo,
            operator,
            no_export,
        } => {
            let operator = actor("operator", &operator)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            p.set_actor(&operator, "Coordinator");
            let name = clo
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (clos, rows) = p.replace_outcomes(&read_file(&clo)?, &name)?;
            let waiting = p.session.definition.outcomes.as_ref().map_or(0, |o| {
                o.mapping
                    .iter()
                    .filter(|m| !m.imported.is_empty() && m.approved_by.is_empty())
                    .count()
            });
            println!(
                "CLO mapping replaced: {clos} CLO(s), {rows} row(s) (recorded: MappingReplaced); \
                 the outcomes recompute from the same scores"
            );
            if waiting > 0 {
                println!(
                    "{waiting} imported row(s) wait for approval (the TP-154 tables stay a draft): \
                     omr clo approve --project {} --approver NAME",
                    shell_arg(&dir)
                );
            }
            if !no_export {
                p = reexport(p, &dir, &project)?;
            }
            Ok(p.close()?)
        }
    }
}

fn cmd_compare(cmd: CompareCmd) -> Result<(), CliError> {
    match cmd {
        CompareCmd::Remark {
            project,
            workbooks,
            out,
            points,
            handwritten,
            no_crops,
            queue,
            operator,
        } => {
            let operator = actor("operator", &operator)?;
            let dir = project_dir(&project);
            let mut p = ExamProject::open(&dir, &operator)?;
            let wbs = omr_app::remark::read_workbook_files(&workbooks)?;
            let given = match &points {
                Some(f) => exam::read_points_file(&read_file(f)?, p.session.definition.questions)?,
                None => Default::default(),
            };
            let handwritten = match &handwritten {
                Some(f) => omr_app::parallel::read_handwritten_csv(&read_file(f)?)?,
                None => Vec::new(),
            };
            let opts = omr_app::parallel::CompareOptions {
                given_points: given,
                handwritten,
                crops: !no_crops,
            };
            let mut run = p.compare_remark(&wbs, &opts)?;
            if queue {
                p.queue_parallel_differences(&mut run)?;
            }
            let summary = p.export_parallel_run(&run, &out)?;
            let c = &run.counts;
            println!("{}", omr_app::parallel::RESTRICTED_BANNER);
            println!("{}", run.licence);
            println!(
                "booklets {}, Remark rows {} ({} in workbooks not scanned here, {} key sheets \
                 graded as students); paired {} by student ID, {} by student ID completing our \
                 incomplete read, {} by answers",
                c.booklets,
                c.remark_rows,
                c.out_of_scope_rows,
                c.key_sheet_rows,
                c.paired_by_id,
                c.paired_by_partial_id,
                c.paired_by_answers
            );
            println!(
                "questions compared {}: equal {} (+{} pending review), different {} (+{} \
                 pending review)",
                c.questions, c.agree, c.agree_pending, c.differ, c.differ_pending
            );
            println!(
                "the exam's totals (its score run): {} settled, {} equal to Remark's total and \
                 total possible; {} provisional, {} equal once their pending questions are \
                 resolved as Remark read them{}",
                c.totals_settled,
                c.totals_settled_equal,
                c.totals_provisional,
                c.totals_provisional_equal_if_remark,
                if c.totals_not_graded > 0 {
                    format!("; {} not graded by the exam", c.totals_not_graded)
                } else {
                    String::new()
                }
            );
            println!(
                "answers only (Remark's key and points on our answers, a check of the \
                 readings): {} equal to Remark's total",
                c.answers_only_equal
            );
            for (f, ours, theirs) in &run.maximum_differences {
                println!(
                    "warning: version {f}: the exam's maximum is {ours}, Remark's total possible \
                     {theirs}: the exam is graded with other points, so its totals cannot equal \
                     Remark's (see Key and points in parallel_run.html)"
                );
            }
            if c.points_differences > 0 {
                println!(
                    "questions whose points differ from Remark's: {}",
                    c.points_differences
                );
            }
            for (k, n) in &c.identity {
                println!("identity difference {k}: {n}");
            }
            if c.key_differences > 0 {
                println!(
                    "key entries that differ from Remark's: {}",
                    c.key_differences
                );
            }
            println!("{}", run.hold_text());
            if c.held_in_review > 0 {
                println!(
                    "next: omr review list --project {} --lane marks",
                    shell_arg(&dir)
                );
            }
            println!(
                "wrote {} files to {} (Restricted)",
                summary.files.len(),
                out.display()
            );
            Ok(p.close()?)
        }
    }
}

/// Runs a command that writes into the output folder `dir`, made when it is missing: when the
/// command fails, the folders made for `dir` are taken away again while empty, so that a failed
/// run leaves no folder behind (`grade` and `key read` make theirs before they look for the
/// scans, `import remark` before it signs and writes its files).
fn in_output_folder<E>(dir: &Path, command: impl FnOnce() -> Result<(), E>) -> Result<(), E> {
    let missing: Vec<PathBuf> = dir
        .ancestors()
        .take_while(|d| !d.as_os_str().is_empty() && !d.exists())
        .map(Path::to_path_buf)
        .collect();
    let result = command();
    if result.is_err() {
        // Innermost first: a folder that holds anything stays, and so do the ones above it.
        for d in &missing {
            if std::fs::remove_dir(d).is_err() {
                break;
            }
        }
    }
    result
}

fn run(cli: Cli) -> Result<(), CliError> {
    match cli.cmd {
        Cmd::Templates { example_spec } => Ok(cmd_templates(example_spec)?),
        Cmd::Sheet {
            cmd:
                SheetCmd::Render {
                    spec,
                    out,
                    copies,
                    key_out,
                    new_key,
                },
        } => cmd_render(&spec, &out, copies, key_out.as_deref(), new_key),
        Cmd::Survey(a) => cmd_survey(a),
        Cmd::Grade(g) => {
            let out = g.out.clone();
            in_output_folder(&out, || cmd_grade(g))
        }
        Cmd::Add(a) => cmd_add(a),
        Cmd::Review { cmd } => cmd_review(cmd),
        Cmd::Key { cmd } => match &cmd {
            KeyCmd::Read { out, .. } => {
                let out = out.clone();
                in_output_folder(&out, || cmd_key(cmd))
            }
            _ => cmd_key(cmd),
        },
        Cmd::Bench(b) => cmd_bench(b),
        Cmd::Import { cmd } => match &cmd {
            ImportCmd::Remark {
                out: Some(out),
                dry_run: false,
                ..
            } => {
                let out = out.clone();
                in_output_folder(&out, || cmd_import(cmd))
            }
            _ => cmd_import(cmd),
        },
        Cmd::Clo { cmd } => cmd_clo(cmd),
        Cmd::Compare { cmd } => cmd_compare(cmd),
        Cmd::Release {
            project,
            reason,
            note,
            operator,
        } => cmd_release(&project, reason.as_deref(), note.as_deref(), &operator),
        Cmd::Export {
            project,
            out,
            blackboard_column,
        } => Ok(cmd_export(
            &project,
            out.as_deref(),
            blackboard_column.as_deref(),
        )?),
    }
}

/// A mistake the parser finds in the command line, said as every other usage mistake (exit 2):
/// clap's words after `omr: `, in place of its `error: `, with the usage line and the pointer
/// to `--help` it adds. Help and the version (on stdout, exit 0), and the help a command given
/// without its subcommand prints (exit 2), are printed as clap prints them.
fn parse_mistake(e: &clap::Error) -> CliError {
    let text = e.render().to_string();
    match text.strip_prefix("error: ") {
        Some(words) => usage(words.trim_end()),
        None => e.exit(),
    }
}

fn main() -> ExitCode {
    let result = match Cli::try_parse() {
        // A panic is an internal error (exit 70), never Rust's default 101.
        Ok(cli) => std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(cli)))
            .unwrap_or_else(|_| {
                Err(AppError::Internal("unexpected panic (see above)".into()).into())
            }),
        Err(e) => Err(parse_mistake(&e)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("omr: {e}");
            ExitCode::from(e.exit_code().clamp(1, 255) as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;
    use clap::builder::StyledStr;

    /// What help never names: a spec section, a requirement or decision ID, a name of the code.
    const NOT_IN_HELP: &[&str] = &[
        "§",
        "(A2)",
        "(A3)",
        "Q-08",
        "TemplateSpec",
        "MappingApproved",
        "MappingReplaced",
        "parallel_run_disagreement",
        "engine",
    ];

    /// The help texts of `c`, its options and its subcommands that break the rules, each named
    /// by the command line that shows it.
    fn help_faults(c: &clap::Command, path: &str, faults: &mut Vec<String>) {
        let text = |s: Option<&StyledStr>| s.map(ToString::to_string).unwrap_or_default();
        let mut judge = |what: String, summary: String, rest: Vec<String>| {
            if summary.is_empty() || summary.contains('\n') || summary.chars().count() > 72 {
                faults.push(format!("{what}: summary {summary:?}"));
            }
            for t in std::iter::once(&summary).chain(&rest) {
                if let Some(w) = NOT_IN_HELP.iter().find(|w| t.contains(*w)) {
                    faults.push(format!("{what}: {w:?} in {t:?}"));
                }
            }
        };
        judge(
            path.to_string(),
            text(c.get_about()),
            vec![
                text(c.get_long_about()),
                text(c.get_before_help()),
                text(c.get_after_help()),
            ],
        );
        for a in c.get_arguments() {
            judge(
                format!("{path} {}", a.get_id()),
                text(a.get_help()),
                vec![text(a.get_long_help())],
            );
        }
        for s in c.get_subcommands() {
            help_faults(s, &format!("{path} {}", s.get_name()), faults);
        }
    }

    /// Every command and option says what it does in one line of at most 72 characters, and no
    /// help names a spec section or a name of the code. The program is `omr` wherever it runs,
    /// also where its file is `omr.exe`.
    #[test]
    fn help_says_each_command_in_one_short_line_and_names_no_spec_section() {
        let cli = Cli::command();
        cli.clone().debug_assert();
        let mut faults = Vec::new();
        if cli.get_bin_name() != Some("omr") {
            faults.push(format!("omr: named {:?}", cli.get_bin_name()));
        }
        help_faults(&cli, "omr", &mut faults);
        assert!(faults.is_empty(), "{}", faults.join("\n"));
    }

    /// Every sheet printed for an exam has a number of its own, whatever its version, and keeps it
    /// when more copies or another version are printed: a number on two sheets reads as one sheet
    /// scanned twice.
    #[test]
    fn every_printed_sheet_has_its_own_number() {
        // The version and the pages of each number.
        let printed = |forms: u16, copies: u32| {
            let exam = omr_model::ExamId(uuid::Uuid::from_u128(1));
            let mut spec = TemplateSpec::standard(exam, 140, 4, CancelMode::EraseOnly);
            spec.forms = forms;
            let t = Template::build(spec).unwrap();
            let key = ExamKey::from_bytes([7; 32]);
            let mut by_number = std::collections::BTreeMap::<u32, Vec<(u16, u16)>>::new();
            for i in sheets(&t, &key, copies) {
                let pages = by_number.entry(i.serial.0).or_default();
                pages.push((i.form.0, i.page.0));
            }
            by_number
        };
        let first = printed(2, 4);
        let whole = |form| (1..=2).map(|page| (form, page)).collect::<Vec<_>>();
        let sheets = (1..=4).map(|n| (n, whole(1)));
        let sheets = sheets.chain((10_001..=10_004).map(|n| (n, whole(2))));
        assert_eq!(first, sheets.collect());
        for later in [printed(2, 9), printed(3, 4)] {
            assert!(first.iter().all(|(n, pages)| later[n] == *pages));
        }
    }

    /// A progress line says the share of the pages done and, until the last, about how long the
    /// rest takes at the pace so far; before any page there is no pace to say.
    #[test]
    fn a_progress_line_says_the_share_done_and_about_how_long_is_left() {
        let start = (0, 0.0);
        assert_eq!(
            pages_done(25, 150, 10_000.0, start),
            "25/150 pages (17 %), about 50 s left"
        );
        assert_eq!(
            pages_done(149, 150, 298_000.0, start),
            "149/150 pages (99 %), about 2 s left"
        );
        assert_eq!(
            pages_done(25, 600, 25_000.0, start),
            "25/600 pages (4 %), about 10 min left"
        );
        assert_eq!(
            pages_done(150, 150, 300_000.0, start),
            "150/150 pages (100 %)"
        );
        assert_eq!(pages_done(0, 150, 0.0, start), "0/150 pages (0 %)");
        assert_eq!(pages_done(0, 0, 0.0, start), "0/0 pages (100 %)");
    }

    /// The time left is measured from the first page done: the time a run takes to read its
    /// files before it is no page's. A first page after 30 s, then one a second, leaves about
    /// 2 min for the last 124 pages, not the 4 min the time since the start would say.
    #[test]
    fn the_time_left_is_measured_from_the_first_page() {
        let page = |done: usize| Progress::Page {
            done,
            total: 150,
            elapsed_ms: (29 + done) as f64 * 1e3,
            page: omr_app::ProvisionalPage {
                page_id: String::new(),
                questions: 0,
                auto_accepted: 0,
                worst_code: None,
            },
        };
        let words = progress_words("grading");
        let lines: Vec<String> = (1..=50).filter_map(|d| words(&page(d))).collect();
        assert_eq!(
            lines,
            [
                "  25/150 pages (17 %), about 2 min left",
                "  50/150 pages (33 %), about 2 min left"
            ]
        );
        assert_eq!(
            pages_done(26, 150, 55_000.0, (1, 30_000.0)),
            "26/150 pages (17 %), about 2 min left"
        );
    }

    /// A roster's warning says once that it is the roster's, as the desktop's Scan log says it:
    /// one that names the student's line in the file as it is, never "roster: roster line 3",
    /// any other after "roster: ". A student number in it is masked either way.
    #[test]
    fn a_roster_warning_says_once_that_it_is_the_rosters() {
        assert_eq!(
            roster_warning("roster line 3: no name"),
            "roster line 3: no name"
        );
        assert_eq!(
            roster_warning("IDs of different lengths: 9 × 9 characters, 1 × 10 characters"),
            "roster: IDs of different lengths: 9 × 9 characters, 1 × 10 characters"
        );
        assert_eq!(
            roster_warning(
                "roster row 4: leading zeros restored (900000017 → 0900000017) under the IAU \
                 student-ID scheme"
            ),
            "roster row 4: leading zeros restored (••••••017 → •••••••017) under the IAU \
             student-ID scheme"
        );
    }
}
