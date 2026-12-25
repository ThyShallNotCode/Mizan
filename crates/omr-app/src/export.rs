//! Exports (§16.3, §17): results CSV/XLSX, item analysis, TP-154 tables, the HTML report, the
//! review queue as JSON, per-booklet responses, the effective key, a run summary and the
//! SHA-384 export manifest. An inferred key marks **every** output: an extra first header row
//! in each CSV, the title of every XLSX/HTML document and `-INFERRED` in every file name.

use crate::AppError;
use crate::app::ExamProject;
use crate::keys::Platform;
use crate::model::{FormSource, PageStatus, ResponseStatus};
use crate::review::Lane;
use omr_model::{Response, Severity};
use omr_report::text::points;
use omr_report::{
    ExportManifest, Headers, HtmlReport, ItemAnalysis, ReportMeta, ResultsTable, Sheet,
    StudentInfo, Tp154, Tp154Labels,
};
use omr_scoring::{GradeScale, RoundingPolicy};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The warning printed on every output of an inferred-key run.
pub const INFERRED_BANNER: &str = "KEY INFERRED FROM THE STUDENTS' MOST COMMON ANSWERS, NOT THE INSTRUCTOR'S KEY: PROVISIONAL, CANNOT BE RELEASED";

/// What was written.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSummary {
    /// File names written (relative to the export folder).
    pub files: Vec<String>,
    /// Files of the earlier export of this exam in the same folder that this one does not write
    /// again (those of a key since replaced, for one), removed ([`write_all`]): only files that
    /// export wrote and nobody changed since.
    pub removed: Vec<String>,
    /// SHA-384 of the canonical export manifest.
    pub manifest_sha384: String,
    /// Item analysis + outcomes (ms).
    pub analysis_ms: f64,
    /// Everything (ms).
    pub total_ms: f64,
}

fn rep(e: omr_report::ReportError) -> AppError {
    AppError::Internal(format!("report: {e}"))
}

fn with_banner(mut s: Sheet, inferred: bool) -> Sheet {
    if inferred {
        s.headers.insert(0, vec![INFERRED_BANNER.to_string()]);
        s.title = format!("{INFERRED_BANNER} | {}", s.title);
    }
    s
}

fn csv_bytes(s: &Sheet) -> Result<Vec<u8>, AppError> {
    let mut out = Vec::new();
    omr_report::write_csv(&mut out, s).map_err(rep)?;
    Ok(out)
}

/// Response code for exports: letter(s), `BLANK`, `MULTI:AC`, `?` pending, `UNREADABLE`. An
/// option beyond the exam's labels (a printed option the exam does not use) keeps its printed
/// letter, never an empty cell.
pub fn response_text(r: &Response, labels: &[String]) -> String {
    let lab = |o: &u8| {
        labels
            .get(usize::from(*o))
            .cloned()
            .unwrap_or_else(|| char::from(b'A' + (*o).min(25)).to_string())
    };
    match r {
        Response::Single(o) => lab(o),
        Response::Blank => "BLANK".into(),
        Response::Multi(v) | Response::Set(v) => {
            format!("MULTI:{}", v.iter().map(lab).collect::<String>())
        }
        Response::Unreadable { .. } => "UNREADABLE".into(),
    }
}

/// The report metadata of an exam.
pub fn meta(p: &ExamProject, title: &str) -> ReportMeta {
    let s = &p.session;
    let def = &s.definition;
    let inferred = s.key.as_ref().is_some_and(|k| k.inferred);
    let full = if inferred {
        format!("{title} - INFERRED KEY, NOT RELEASABLE")
    } else {
        title.to_string()
    };
    let mut m = ReportMeta::new(&full, &s.snapshot_utc);
    m.course_code = (!def.course_code.is_empty()).then(|| def.course_code.clone());
    m.course_name = (!def.course_title.is_empty()).then(|| def.course_title.clone());
    m.course_name_ar = (!def.course_title_ar.is_empty()).then(|| def.course_title_ar.clone());
    m.term = (!def.term.is_empty()).then(|| def.term.clone());
    m.program = Some(format!("Mizan {}", crate::build::current().version_text()));
    m.engine_manifest = Some(s.manifest.config_sha384.clone());
    m.template_hash = Some(s.manifest.template_sha384.clone());
    if let Some(sc) = &p.scoring
        && let Ok(run) = &sc.run
    {
        m.score_run_id = Some(run.run_id.clone());
        m.key_version = Some(run.key_version);
        m.policy_version = Some(run.policy_version);
    }
    m.chain_head = p.store().and_then(|st| st.head()).map(|(_, h)| h);
    m.draft = inferred;
    m
}

/// Display data per student: the roster's; without a roster, the section bubbled on each
/// student's sheet (so a rosterless exam still splits by section).
fn students(p: &ExamProject) -> BTreeMap<omr_model::StudentKey, StudentInfo> {
    let s = &p.session;
    match &s.definition.roster {
        Some(rows) => rows
            .iter()
            .map(|r| {
                (
                    omr_model::StudentKey(omr_identity::normalize_id(&r.id)),
                    StudentInfo {
                        sis_id: Some(r.id.clone()),
                        name: (!r.name.is_empty()).then(|| r.name.clone()),
                        name_ar: (!r.name_ar.is_empty()).then(|| r.name_ar.clone()),
                        section: (!r.section.is_empty()).then(|| r.section.clone()),
                    },
                )
            })
            .collect(),
        None => s
            .booklets
            .iter()
            .filter(|b| !b.sheet_section.is_empty())
            .filter_map(|b| {
                let k = b.identity.student.clone()?;
                Some((
                    omr_model::StudentKey(k.clone()),
                    StudentInfo {
                        sis_id: Some(k),
                        name: None,
                        name_ar: None,
                        section: Some(b.sheet_section.clone()),
                    },
                ))
            })
            .collect(),
    }
}

/// The review queue as JSON (queue order per lane, then resolved items).
pub fn review_json(p: &ExamProject) -> Value {
    let s = &p.session;
    let labels = s.definition.option_labels();
    let item_json = |it: &crate::review::ReviewItem| {
        let b = it.booklet.map(|b| &s.booklets[b]);
        let page = it.page.map(|pi| &s.pages[pi]);
        json!({
            "id": it.id,
            "lane": it.lane.label(),
            "kind": format!("{:?}", it.kind),
            "code": it.code,
            "sub_reason": it.sub_reason,
            "severity": format!("{:?}", it.severity).to_uppercase(),
            "title": it.title,
            "detail": it.detail,
            "booklet": b.map(|b| b.booklet_id.clone()),
            "serial": b.map(|b| b.serial),
            "page_id": page.map(|p| p.page_id.clone()),
            "source": page.map(|p| crate::append::shown_source_name(&s.sources[p.source].name)),
            "source_page": page.map(|p| p.index + 1),
            "question": it.question.map(|q| q + 1),
            "suggestion": it.suggestion.as_ref().map(|d| d.text(&labels, &s.definition.forms)),
            "fills": it.fills.iter().map(|f| (f * 1000.0).round() / 1000.0).collect::<Vec<_>>(),
            "group_key": format!("{:016x}", it.group_key),
            "crop": it.crop,
            "state": format!("{:?}", it.state),
            "resolution": it.resolution.as_ref().map(|d| d.text(&labels, &s.definition.forms)),
            "store_exceptions": it.store_exceptions,
        })
    };
    let mut lanes = serde_json::Map::new();
    for lane in Lane::ALL {
        lanes.insert(
            lane.label().into(),
            Value::Array(p.queue(Some(lane)).into_iter().map(item_json).collect()),
        );
    }
    let resolved: Vec<Value> = s
        .review
        .items
        .iter()
        .filter(|i| !i.is_open())
        .map(item_json)
        .collect();
    json!({
        "exam": s.definition.title,
        "key_inferred": s.key.as_ref().is_some_and(|k| k.inferred),
        "open": s.review.items.iter().filter(|i| i.is_open()).count(),
        "open_blocking": s.open_blocking(),
        "lanes": lanes,
        "resolved": resolved,
        "history": s.review.history,
    })
}

/// Whether the exports in a folder show the exam as it stands ([`exports_state`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportsState {
    /// The folder holds no exports of the exam.
    None,
    /// They show the exam as it stands.
    Current,
    /// They were written before a later change (a decision, the key, the roster): writing the
    /// exports again updates them.
    Older,
}

/// Whether the exports written into `dir` show the exam as it stands: the booklets file they
/// hold (every answer, its status, every score, grade and student) is compared with the one
/// they would hold now, so exports the command line wrote count too. Nothing is analysed: it
/// is cheap enough to ask after every change.
pub fn exports_state(p: &ExamProject, dir: &Path) -> ExportsState {
    let Ok((name, now)) = booklets_file(p) else {
        return ExportsState::Older;
    };
    match std::fs::read(dir.join(&name)) {
        Ok(written) if written == now => ExportsState::Current,
        Ok(_) => ExportsState::Older,
        // exports of the other key (an inferred one, or the real one since) are older
        Err(_) => {
            let other = if name.contains("-INFERRED") {
                "booklets.json"
            } else {
                "booklets-INFERRED.json"
            };
            if dir.join(other).exists() {
                ExportsState::Older
            } else {
                ExportsState::None
            }
        }
    }
}

/// The booklets file as the exports write it: its name and bytes.
fn booklets_file(p: &ExamProject) -> Result<(String, Vec<u8>), AppError> {
    let inferred = p.session.key.as_ref().is_some_and(|k| k.inferred);
    let sfx = if inferred { "-INFERRED" } else { "" };
    let mut bk = booklets_json(p);
    bk["banner"] = json!(inferred.then_some(INFERRED_BANNER));
    let bytes = serde_json::to_vec_pretty(&bk).map_err(|e| AppError::Internal(e.to_string()))?;
    Ok((format!("booklets{sfx}.json"), bytes))
}

/// Per-booklet responses, forms, identity and scores.
pub fn booklets_json(p: &ExamProject) -> Value {
    let s = &p.session;
    let labels = s.definition.option_labels();
    let run = p.scoring.as_ref().and_then(|sc| sc.run.as_ref().ok());
    let grades = p.scoring.as_ref().map(|sc| sc.grades()).unwrap_or_default();
    let rows: Vec<Value> = s
        .booklets
        .iter()
        .enumerate()
        .map(|(bi, b)| {
            let row = p
                .scoring
                .as_ref()
                .and_then(|sc| sc.row_of.get(bi).copied().flatten());
            let score = row.and_then(|r| run.map(|run| &run.students[r]));
            let grade = row.and_then(|r| grades.get(r).cloned().flatten());
            json!({
                "booklet": b.booklet_id,
                "serial": b.serial,
                "pages": b.pages.iter().map(|&pi| {
                    let pg = &s.pages[pi];
                    json!({"page_id": pg.page_id, "source": s.sources[pg.source].name, "page": pg.index + 1})
                }).collect::<Vec<_>>(),
                "form": b.form.map(|f| s.definition.forms[f].clone()),
                "form_source": format!("{:?}", b.form_source),
                "declared": b.declared_text,
                "inference_margin_nats": b.inference.as_ref().map(|i| i.margin_milli as f64 / 1000.0),
                "student": b.identity.student,
                "section_on_sheet": b.sheet_section,
                "exam_type_on_sheet": b.exam_type,
                "id_read": b.identity.read,
                "identity_status": format!("{:?}", b.identity.status),
                "identity_codes": b.identity.exceptions.iter().map(|e| format!("{}{}", e.code, e.sub_reason.as_ref().map(|r| format!(":{r}")).unwrap_or_default())).collect::<Vec<_>>(),
                "responses": b.questions.iter().map(|q| response_text(&q.current, &labels)).collect::<Vec<_>>(),
                "auto": b.questions.iter().map(|q| q.status == ResponseStatus::Auto).collect::<Vec<_>>(),
                "status": b.questions.iter().map(|q| format!("{:?}", q.status)).collect::<Vec<_>>(),
                "codes": b.questions.iter().map(|q| q.recognized.exceptions.iter().map(|e| e.code.clone()).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "score": score.map(|r| json!({
                    "status": format!("{:?}", r.status),
                    "raw": r.raw.to_string(),
                    "max": r.max.to_string(),
                    "percent": r.final_pct.map(|x| omr_scoring::decimal_string(&x, 2, omr_scoring::RoundingStrategy::MidpointAwayFromZero)),
                })),
                "grade": grade.map(|g| g.code().to_string()),
            })
        })
        .collect();
    json!({ "booklets": rows })
}

/// Run summary (counts, timings, gate).
pub fn summary_json(p: &ExamProject) -> Value {
    let s = &p.session;
    let mut by_code: BTreeMap<String, usize> = BTreeMap::new();
    for it in s.review.items.iter().filter(|i| i.is_open()) {
        *by_code.entry(it.code.clone()).or_default() += 1;
    }
    let q_total: usize = s.booklets.iter().map(|b| b.questions.len()).sum();
    let q_auto: usize = s
        .booklets
        .iter()
        .flat_map(|b| &b.questions)
        .filter(|q| q.status == ResponseStatus::Auto)
        .count();
    let count = |st: PageStatus| s.pages.iter().filter(|p| p.status == st).count();
    let rescans = s
        .pages
        .iter()
        .filter(|p| p.refusal.as_ref().is_some_and(|e| e.code == "COL-003"))
        .count();
    // The item analysis's exam notes (§12.3 small N: SCO-023; α: SCO-018) and its flag counts
    // by code (a probable mis-key at normal confidence is SCO-001 and queued; a low-confidence
    // one SCO-002 `proposed_miskey`, not blocking). Flag details stay in the item analysis.
    let analysis = p.analytics().map(|a| {
        let mut flags: BTreeMap<String, usize> = BTreeMap::new();
        for e in a
            .exceptions
            .iter()
            .filter(|e| e.code == "SCO-001" || e.code == "SCO-002")
        {
            let k = match &e.sub_reason {
                Some(r) => format!("{} {r}", e.code),
                None => e.code.clone(),
            };
            *flags.entry(k).or_default() += 1;
        }
        json!({
            "notes": a.exceptions.iter().filter(|e| e.code == "SCO-018" || e.code == "SCO-023").map(|e| json!({
                "code": e.code,
                "severity": format!("{:?}", e.severity).to_uppercase(),
                "detail": e.detail,
            })).collect::<Vec<_>>(),
            "flags_by_code": flags,
            "flag_stability": a.stability.as_ref().map(|st| json!({
                "method": format!("{:?}", st.method),
                "resamples": st.resamples,
            })),
        })
    });
    json!({
        "exam": s.definition.title,
        "template": s.definition.template.id(),
        "questions": s.definition.questions,
        "forms": s.definition.forms,
        "key": match &s.key {
            None => "none",
            Some(_) if s.key_unconfirmed() => "key sheets, NOT CONFIRMED",
            Some(k) if k.inferred => "INFERRED",
            Some(_) if s.key_sheets.any() && !s.key_sheets.superseded => "key sheets, confirmed",
            Some(_) => "provided",
        },
        "key_sheets": s.key_sheets.sheets.len(),
        "pages": {
            "total": s.pages.len(),
            "read": count(PageStatus::Read),
            "refused": count(PageStatus::Refused),
            "unattributed": count(PageStatus::Unattributed),
            "duplicate": count(PageStatus::Duplicate) - rescans,
            "rescan_superseded": rescans,
            "blank": count(PageStatus::Blank),
            "key_sheet": count(PageStatus::KeySheet),
        },
        "booklets": s.booklets.len(),
        // Roster students without a booklet (provisional while an identity item is open).
        "absent": p.absent_students().len(),
        "questions_total": q_total,
        "questions_auto_accepted": q_auto,
        "review_rate": if q_total == 0 { 0.0 } else { (q_total - q_auto) as f64 / q_total as f64 },
        "open_items_by_code": by_code,
        "open_blocking": s.open_blocking(),
        "release_blocked": s.release_blocked(),
        "miskey_check": if s.flags.computing() { "computing" } else { "done" },
        "item_analysis": analysis,
        "released": s.release.as_ref().map(|r| json!({
            "at_utc": r.at_utc,
            "score_run": r.score_run,
            "key_version": r.key_version,
            "superseded_by": r.superseded,
        })),
        "batch_exceptions": s.batch_exceptions.iter().map(|e| format!("{} {:?} {}", e.code, e.severity, e.sub_reason.clone().unwrap_or_default())).collect::<Vec<_>>(),
        "score_run": p.scoring.as_ref().map(|sc| match &sc.run {
            Ok(r) => json!({"run_id": r.run_id, "exceptions": r.exceptions.iter().filter(|e| e.severity >= Severity::Error).count()}),
            Err(e) => json!({"error": e}),
        }),
        "timings_ms": s.timings,
        "engine": s.manifest,
    })
}

/// File name of the Blackboard Learn grade-center upload ([`blackboard_csv`]).
pub const BLACKBOARD_FILE: &str = "blackboard_grade_center.csv";

/// Removes Blackboard uploads written into `dir` by an earlier export (`BLACKBOARD_FILE` and the
/// CLI's `blackboard_grade_center-column-<ID>.csv`) once the results they carry are no longer
/// released.
fn remove_stale_uploads(dir: &Path) -> Result<(), AppError> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Ok(());
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        let stale = name == BLACKBOARD_FILE
            || (name.starts_with("blackboard_grade_center-column-") && name.ends_with(".csv"));
        if stale && e.path().is_file() {
            std::fs::remove_file(e.path()).map_err(|err| io_at(&e.path(), err))?;
        }
    }
    Ok(())
}

/// The files of the earlier export of this exam in `dir` that an export writing `files` does not
/// write again (those of a key since replaced, for one), in the order `dir`'s `manifest.json`
/// lists them. Only Mizan's own: that manifest must be one of this
/// exam's exports (purpose `grades`, its signed checkpoint naming the project the new
/// `manifest` names), and each file must be as that export wrote it (the SHA-384 it lists). A
/// file someone changed or added, the files of another exam or of another kind of export, and
/// any file when either manifest is unsigned (an exam without a project store) are never among
/// them.
fn older_files(dir: &Path, manifest: &[u8], files: &[(String, Vec<u8>)]) -> Vec<String> {
    let project = |m: &Value| {
        m.pointer("/signature/checkpoint/project")
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let read = |bytes: &[u8]| serde_json::from_slice::<Value>(bytes).ok();
    let Some(ours) = read(manifest).as_ref().and_then(project) else {
        return Vec::new();
    };
    let Some(earlier) = std::fs::read(dir.join("manifest.json"))
        .ok()
        .and_then(|b| read(&b))
    else {
        return Vec::new();
    };
    if earlier["purpose"] != "grades" || project(&earlier).as_deref() != Some(ours.as_str()) {
        return Vec::new();
    }
    let written: std::collections::BTreeSet<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
    earlier["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            let name = f["path"]
                .as_str()
                .filter(|n| export_name(n) && !written.contains(n))?;
            let listed = f["sha384"].as_str()?;
            let bytes = std::fs::read(dir.join(name)).ok()?;
            (omr_store::jcs::sha384_hex(&bytes) == listed).then(|| name.to_string())
        })
        .collect()
}

/// A name an export gives one of its files: letters, digits, `.`, `_` and `-`, not starting
/// with `.`, and not `manifest.json`: a file directly in the export folder, never another path.
fn export_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name != "manifest.json"
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// One quoted CSV field with the §16.3 formula guard (a leading `=`, `+`, `-`, `@`, TAB or CR
/// on a text field gets a `'` prefix).
fn quoted_text(s: &str) -> String {
    let guarded = if s.starts_with(['=', '+', '-', '@', '\t', '\r']) {
        format!("'{s}")
    } else {
        s.to_string()
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

/// Checks a Blackboard grade-column ID (the `|835932` suffix of a downloaded column header).
pub fn check_blackboard_column_id(id: &str) -> Result<(), AppError> {
    let t = id.trim().trim_start_matches('|');
    if t.is_empty() || t.len() > 32 || !t.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err(AppError::Input(format!(
            "Blackboard column ID `{id}`: copy the number after `|` in the column's header of a \
             Grade Center download (e.g. 835932), or leave it out to create a new column"
        )));
    }
    Ok(())
}

/// The Blackboard Learn grade-center upload ("Work offline", §16.3 LMS gradebook CSVs,
/// PAR-08; the REST connector of §16.1 is deferred), or `None` when the exam must not be
/// pushed: results not released (or changed since, §10.8), an inferred key (never
/// releasable), no roster (rosterless assessments are never pushed, §16.1) or no score run.
///
/// Format, from Blackboard's documentation: the upload is comma-delimited with one header row
/// and one record per line; students are matched by **Username** (the only student column
/// needed) and grade columns by the system's column ID, written as `|<id>` at the end of the
/// header; a header without an ID creates a new column. A downloaded grade column reads
/// `Quiz1 [Total Pts: 2.5 Score] |835932`.
/// - <https://help.anthology.com/blackboard/instructor/en/grading/work-offline-with-grade-data/upload-a-file-to-gradebook.html>
///   ("The unique identifier used for each student is the student's username. The unique
///   identifier for each column is a column ID number"; CSV or tab-delimited only)
/// - <https://help.blackboard.com/Learn/Instructor/Original/Grade/Grading_Tasks/Work_Offline_With_Grade_Data>
///   (Original course view: header row required, comma-delimited values in quotes)
/// - <https://blogs.ubc.ca/wtamagi/2014/11/06/using-datalink-sidekick-scanner-with-blackboard-connect/>
///   (a downloaded header: `Last Name, First Name, Username, Student ID, …, Quiz1 [Total
///   Pts: 2.5] |835932`)
///
/// Only what the upload needs is written (§16.3, data minimisation): `Username` = the roster
/// student ID (IAU Blackboard usernames are the university ID) and the raw score of the
/// students whose result is final (`Scored`, identity settled, no open blocking item on the
/// booklet, no open exam- or batch-scope item and no open unattributed page); everyone else is
/// left out, so Blackboard keeps
/// their current value. No names, sections or national IDs. CSV: UTF-8 with BOM, CRLF, every
/// field quoted; the Restricted label is carried by the export manifest (§16.3: CSV
/// "manifest only").
pub fn blackboard_csv(
    p: &ExamProject,
    column_id: Option<&str>,
) -> Result<Option<Vec<u8>>, AppError> {
    let s = &p.session;
    let def = &s.definition;
    if s.key.as_ref().is_none_or(|k| k.inferred) || def.roster.is_none() || !s.released() {
        return Ok(None);
    }
    let Some(sc) = &p.scoring else {
        return Ok(None);
    };
    let Ok(run) = &sc.run else {
        return Ok(None);
    };
    if let Some(id) = column_id {
        check_blackboard_column_id(id)?;
    }
    // Exam- and batch-scope blockers, and unattributed pages (no serial on these sheets:
    // they block every student of the batch, §13.1), hold everyone back.
    let blocked_all = s
        .review
        .items
        .iter()
        .any(|i| i.is_open() && i.severity >= Severity::Error && i.booklet.is_none());
    let mut rows: Vec<(String, String)> = Vec::new();
    let mut max: Option<String> = None;
    if !blocked_all {
        for (bi, b) in s.booklets.iter().enumerate() {
            let Some(r) = sc.row_of.get(bi).copied().flatten() else {
                continue;
            };
            let res = &run.students[r];
            let open = s
                .review
                .items
                .iter()
                .any(|i| i.is_open() && i.severity >= Severity::Error && i.booklet == Some(bi));
            let Some(student) = b.identity.student.as_ref() else {
                continue;
            };
            if res.status != omr_scoring::AssessmentStatus::Scored || open {
                continue;
            }
            max.get_or_insert_with(|| points(&res.max));
            rows.push((student.clone(), points(&res.raw)));
        }
    }
    rows.sort();
    let name = [def.course_code.trim(), def.title.trim()]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let max = max.unwrap_or_else(|| {
        run.students
            .first()
            .map_or_else(|| "0".into(), |r| points(&r.max))
    });
    let mut header = format!("{name} [Total Pts: {max} Score]");
    if let Some(id) = column_id {
        header.push_str(&format!(" |{}", id.trim().trim_start_matches('|')));
    }
    let mut out = String::from("\u{feff}");
    out.push_str(&format!(
        "{},{}\r\n",
        quoted_text("Username"),
        quoted_text(&header)
    ));
    for (user, score) in rows {
        out.push_str(&format!("{},\"{score}\"\r\n", quoted_text(&user)));
    }
    Ok(Some(out.into_bytes()))
}

/// `manifest.json` as written (§17.1): the canonical manifest (whose SHA-384 `ExportCreated`
/// records) with a `signature` member added: the device key's ECDSA P-384 signature over the
/// canonical manifest without that member, and the signed checkpoint taken just before the
/// export (its `ChainCheckpoint` event is the chain head the manifest cites). A verifier
/// removes `signature`, re-canonicalises and checks both. Without a project store (in-memory
/// runs) the manifest is written unsigned.
/// A manifest written outside a project (an import's files), signed with this computer's
/// key (§16.3): the canonical JSON with a `signature` member.
pub fn sign_detached(canonical: &[u8]) -> Result<Vec<u8>, AppError> {
    use omr_store::CheckpointSigner;
    let signer = crate::keys::device_signer()?;
    let sig = signer
        .sign(canonical)
        .map_err(|e| AppError::Store(format!("manifest signature: {e}")))?;
    let mut v: Value = serde_json::from_slice(canonical)
        .map_err(|e| AppError::Internal(format!("manifest: {e}")))?;
    v["signature"] = json!({
        "alg": signer.algorithm(),
        "key_id": signer.key_id(),
        "public_key": hex::encode(signer.public_key()),
        "value": hex::encode(sig),
    });
    omr_store::jcs::value_to_jcs(&v)
        .map(String::into_bytes)
        .map_err(|e| AppError::Internal(format!("manifest: {e}")))
}

fn signed_manifest(p: &ExamProject, canonical: &[u8]) -> Result<Vec<u8>, AppError> {
    let Some(st) = p.store() else {
        return Ok(canonical.to_vec());
    };
    use omr_store::CheckpointSigner;
    let signer = crate::keys::device_signer()?;
    let sig = signer
        .sign(canonical)
        .map_err(|e| AppError::Store(format!("manifest signature: {e}")))?;
    let cp = st.latest_checkpoint()?.map(|c| {
        json!({
            "project": c.project, "seq": c.seq, "head_hash": c.head_hash,
            "hlc_ts": c.hlc_ts.to_string(), "alg": c.alg, "key_id": c.key_id,
            "public_key": hex::encode(&c.public_key), "signature": hex::encode(&c.signature),
        })
    });
    let mut v: Value = serde_json::from_slice(canonical)
        .map_err(|e| AppError::Internal(format!("manifest: {e}")))?;
    v["signature"] = json!({
        "alg": signer.algorithm(),
        "key_id": signer.key_id(),
        "public_key": hex::encode(signer.public_key()),
        "value": hex::encode(sig),
        "checkpoint": cp,
    });
    omr_store::jcs::value_to_jcs(&v)
        .map(String::into_bytes)
        .map_err(|e| AppError::Internal(format!("manifest: {e}")))
}

/// Review crops of `items` into `dir` (§9.10, §13.3): Restricted snippets of the sheets, so
/// they leave the project like any export: a checked destination (SYS-015), private files and
/// a signed `manifest.json` (label `restricted`, `pii: true`, purpose `review-crops`), written
/// as [`write_all`] writes them; the caller records `ExportCreated`. Items without a crop (no
/// stored page) are skipped.
pub fn write_crops(p: &ExamProject, dir: &Path, items: &[u64]) -> Result<ExportSummary, AppError> {
    let t0 = std::time::Instant::now();
    crate::keys::in_export_dir(dir, || {
        let def = &p.session.definition;
        let m = meta(p, &format!("{} review crops", def.title));
        let mut manifest = ExportManifest::new(&m, "review-crops", true);
        let mut files = Vec::new();
        for &id in items {
            let Ok(c) = p.crop(id) else {
                continue;
            };
            let png = crate::crops::png(&c).map_err(AppError::Internal)?;
            let name = format!("item-{id:05}.png");
            manifest.add(&name, &png);
            files.push((name, png));
        }
        let signed = signed_manifest(p, &manifest.to_canonical_json())?;
        write_files(dir, &with_manifest(&files, &signed), &[])
            .map_err(|stop| stopped_at(dir, stop))?;
        let mut names: Vec<String> = files.into_iter().map(|(n, _)| n).collect();
        names.push("manifest.json".into());
        Ok(ExportSummary {
            files: names,
            removed: Vec::new(),
            manifest_sha384: manifest.sha384_hex(),
            analysis_ms: 0.0,
            total_ms: t0.elapsed().as_secs_f64() * 1e3,
        })
    })
}

/// Writes `files` into `dir` as a Restricted export: a checked destination (SYS-015), private
/// files and a signed `manifest.json` (label `restricted`, `pii: true`, `purpose`), written whole
/// or not at all, as [`write_all`] writes them; the caller records `ExportCreated`.
pub fn write_signed(
    p: &ExamProject,
    dir: &Path,
    title: &str,
    purpose: &str,
    files: &[(String, Vec<u8>)],
) -> Result<ExportSummary, AppError> {
    let t0 = std::time::Instant::now();
    crate::keys::in_export_dir(dir, || {
        let m = meta(p, title);
        let mut manifest = ExportManifest::new(&m, purpose, true);
        for (name, bytes) in files {
            manifest.add(name, bytes);
        }
        let signed = signed_manifest(p, &manifest.to_canonical_json())?;
        write_files(dir, &with_manifest(files, &signed), &[])
            .map_err(|stop| stopped_at(dir, stop))?;
        let mut names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
        names.push("manifest.json".into());
        Ok(ExportSummary {
            files: names,
            removed: Vec::new(),
            manifest_sha384: manifest.sha384_hex(),
            analysis_ms: 0.0,
            total_ms: t0.elapsed().as_secs_f64() * 1e3,
        })
    })
}

/// Masks student numbers in text shown outside the exports (a terminal, a log): every run of
/// seven or more digits keeps its last three (`•••••••123`), so scrollback and CI logs hold no
/// full student number (PDPL data minimisation); `--reveal` shows them and is recorded. A digit
/// is one in any script a keyboard types (ASCII, Arabic-Indic `٠`–`٩`, Eastern Arabic-Indic
/// `۰`–`۹`, full-width `０`–`９`), and the digits kept stay as they were written.
pub fn mask_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run: Vec<char> = Vec::new();
    let flush = |run: &mut Vec<char>, out: &mut String| {
        let n = run.len();
        if n >= 7 {
            out.extend(std::iter::repeat_n('•', n - 3));
            out.extend(&run[n - 3..]);
        } else {
            out.extend(run.iter());
        }
        run.clear();
    };
    for c in text.chars() {
        if is_digit(c) {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    out
}

/// True for a digit in a script [`mask_numbers`] reads.
fn is_digit(c: char) -> bool {
    matches!(
        c,
        '0'..='9' | '\u{0660}'..='\u{0669}' | '\u{06F0}'..='\u{06F9}' | '\u{FF10}'..='\u{FF19}'
    )
}

/// [`mask_numbers`] over every string of a JSON value, except the content-derived booklet and
/// page identifiers (hashes, not people).
pub fn mask_json(v: &mut Value) {
    match v {
        Value::String(s) => *s = mask_numbers(s),
        Value::Array(a) => a.iter_mut().for_each(mask_json),
        Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                if !matches!(k.as_str(), "booklet" | "page_id" | "group_key") {
                    mask_json(x);
                }
            }
        }
        _ => {}
    }
}

/// A path as one argument of a printed next command, so that the command can be pasted as it
/// is printed: quoted for the shells of this system when it holds a space or another character
/// a shell acts on ([`shell_arg_for`]), as in `omr release --project "C:\OMR Exams\cs211"`.
pub fn shell_arg(p: &Path) -> String {
    shell_arg_for(Platform::current(), &p.display().to_string())
}

/// [`shell_arg`] for the shells of `platform`. Letters, digits and `/ . _ - + :` are written as
/// they are on every system. On Windows so is the path separator `\`, and any other path is put
/// in double quotes, which Command Prompt and PowerShell both read as one argument (single
/// quotes mean nothing to Command Prompt); a `\` before the closing quote is doubled, or the
/// program would read that quote as a part of the path. On the other systems `,` and `@` are
/// written as they are too, and any other path is put in single quotes, a single quote inside it
/// as `'\''`. The empty path (the current folder) is written `.`: an empty argument would be no
/// argument. Between double quotes PowerShell still reads a `$` or a backtick, and Command
/// Prompt a `%NAME%`: no quoting suits both shells.
pub fn shell_arg_for(platform: Platform, path: &str) -> String {
    if path.is_empty() {
        return ".".into();
    }
    let windows = platform == Platform::Windows;
    // PowerShell reads a `,` between two words as a list of them, and a leading `@` as an
    // operator.
    let plain = if windows { "\\/._-+:" } else { "/._-+:,@" };
    if path
        .chars()
        .all(|c| c.is_alphanumeric() || plain.contains(c))
    {
        path.to_string()
    } else if windows {
        let closing = path.len() - path.trim_end_matches('\\').len();
        format!("\"{path}{}\"", "\\".repeat(closing))
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

/// The folder a printed next command names for the exam whose project package is `root`: the
/// exam folder that holds it as `project.omrproj` (the folder `grade --out` names), else the
/// package itself. `--project` takes either.
fn exam_folder(root: &Path) -> PathBuf {
    match root.parent() {
        Some(dir) if root.file_name().is_some_and(|n| n == "project.omrproj") => dir.into(),
        _ => root.into(),
    }
}

/// A file error that names the file or folder it happened on, with what went wrong in words
/// ([`io_words`]; still an I/O error of the same kind, exit code 8): the system's text alone
/// ("The system cannot find the path specified") does not say which of a command's paths it
/// means.
pub fn io_at(path: &Path, e: std::io::Error) -> AppError {
    AppError::Io(std::io::Error::new(
        e.kind(),
        format!("{}: {}", path.display(), io_words(&e)),
    ))
}

/// What went wrong with a file or folder, in words: one that is not there, one Mizan is not
/// allowed to use and one already there are said as such; any other error in the system's
/// words, without its error number (" (os error 32)") and its full stop.
pub fn io_words(e: &std::io::Error) -> String {
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::NotFound => "no such file or folder".into(),
        ErrorKind::PermissionDenied => "Mizan is not allowed to use it".into(),
        ErrorKind::AlreadyExists => "a file or folder of that name is already there".into(),
        _ => system_text(e),
    }
}

/// What went wrong reading the file `p`, in words ([`io_words`]), with a folder in its place said
/// as a folder on every system: Windows refuses to read a folder as a file as it refuses a file
/// Mizan is not allowed to use, and other systems say "Is a directory". A folder where an export
/// writes a file's new contents is said the same way ([`stopped_at`]).
pub fn read_words(p: &Path, e: &std::io::Error) -> String {
    if p.is_dir() {
        "a folder, not a file".into()
    } else {
        io_words(e)
    }
}

/// Where writing an export file stopped (see [`write_files`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stopped {
    /// Writing its new contents beside it: the disk or the folder would not take them.
    Writing,
    /// Putting them in its place: the file there could not be replaced.
    Replacing,
    /// Taking away a file of an earlier export that this one does not write again.
    Removing,
}

/// Writes `files` into `dir`, each whole, in their order (`manifest.json` last), and takes away
/// the files of `gone`, an earlier export's that this one does not write again. Each file's
/// new contents are written beside it first, as a private copy, synced, and no file is
/// replaced before every copy is written whole: an export that stops there (a full disk, a folder
/// Mizan is not allowed to write to) leaves the files an earlier export wrote as they were, and
/// no copy behind. A file that cannot be replaced or taken away (on Windows, one that another
/// program holds open, as Excel holds a workbook) is found before any file is replaced too. Then
/// each copy takes its file's place in one step, and the files of `gone` are taken away before
/// the last file (`manifest.json`) takes its place. A file that cannot be replaced or taken away
/// even then (a read-only file on Windows; a folder in its place on other systems, where nothing
/// is checked first) stops the export there: the files before it are replaced and
/// `manifest.json` is still the earlier export's, which lists the files left to take away. An
/// error names the file where the export stopped.
pub(crate) fn write_files<'a>(
    dir: &Path,
    files: &[(&'a str, &[u8])],
    gone: &[&'a str],
) -> Result<(), (&'a str, Stopped, std::io::Error)> {
    use crate::keys::{replace_staged, replaceable, stage_private};
    for (i, &(name, bytes)) in files.iter().enumerate() {
        if let Err(e) = stage_private(&dir.join(name), bytes) {
            unstage(dir, &files[..i]);
            return Err((name, Stopped::Writing, e));
        }
    }
    for &(name, _) in files {
        if let Err(e) = replaceable(&dir.join(name)) {
            unstage(dir, files);
            return Err((name, Stopped::Replacing, e));
        }
    }
    for &name in gone {
        if let Err(e) = replaceable(&dir.join(name)) {
            unstage(dir, files);
            return Err((name, Stopped::Removing, e));
        }
    }
    for (i, &(name, _)) in files.iter().enumerate() {
        if i + 1 == files.len() {
            for &old in gone {
                match std::fs::remove_file(dir.join(old)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                        unstage(dir, &files[i..]);
                        return Err((old, Stopped::Removing, e));
                    }
                    _ => {}
                }
            }
        }
        if let Err(e) = replace_staged(&dir.join(name)) {
            unstage(dir, &files[i + 1..]);
            return Err((name, Stopped::Replacing, e));
        }
    }
    crate::keys::sync_dir(dir);
    Ok(())
}

/// Removes the copies of `files` written beside them in `dir` that will not be put in place.
fn unstage(dir: &Path, files: &[(&str, &[u8])]) {
    for &(name, _) in files {
        crate::keys::unstage(&dir.join(name));
    }
}

/// Where [`write_files`] stopped in `dir`, as a file error that names it by its path, in words
/// ([`io_at`]): the file, or the copy of its new contents beside it when something that could
/// not be taken away stands where that copy goes (a folder, said as a folder on every system as
/// [`read_words`] says it; a copy another program holds open). A disk or a folder that would not
/// take the new contents leaves no copy: the file is named.
pub(crate) fn stopped_at(
    dir: &Path,
    (name, stopped, e): (&str, Stopped, std::io::Error),
) -> AppError {
    let path = dir.join(name);
    let copy = crate::keys::staged_path(&path);
    if stopped == Stopped::Writing && copy.exists() {
        let words = read_words(&copy, &e);
        AppError::Io(std::io::Error::new(
            e.kind(),
            format!("{}: {words}", copy.display()),
        ))
    } else {
        io_at(&path, e)
    }
}

/// The files of an export as [`write_files`] takes them, `manifest.json` last.
fn with_manifest<'a>(
    files: &'a [(String, Vec<u8>)],
    manifest: &'a [u8],
) -> Vec<(&'a str, &'a [u8])> {
    let mut all: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    all.push(("manifest.json", manifest));
    all
}

/// An export file that could not be written, named, with what to do about the usual cause (still
/// an I/O error, exit code 8): its new contents stop on a full disk, or in a folder Mizan is not
/// allowed to write to; the file in its place, or a file of an earlier export to take away,
/// cannot be replaced or taken away while another program holds it open (on Windows a file open
/// in Excel is locked against it).
fn unwritten(name: &str, stopped: Stopped, e: std::io::Error) -> AppError {
    use std::io::ErrorKind;
    let todo = match (stopped, e.kind()) {
        (Stopped::Writing, ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => {
            "; the disk is full: free some space on it"
        }
        (Stopped::Writing, ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem) => {
            "; Mizan is not allowed to write to this folder: allow it, or use another folder"
        }
        (Stopped::Writing, _) => "",
        (Stopped::Replacing | Stopped::Removing, _) => {
            "; if it is open in another program, such as Excel, close it"
        }
    };
    let what = match stopped {
        Stopped::Removing => ", written by an earlier export, could not be removed",
        Stopped::Writing | Stopped::Replacing => " could not be written",
    };
    AppError::Io(std::io::Error::new(
        e.kind(),
        format!("{name}{what} ({}){todo}", system_text(&e)),
    ))
}

/// The system's words for an I/O error, inside a sentence: without its error number
/// (" (os error 32)") and its full stop.
fn system_text(e: &std::io::Error) -> String {
    let t = e.to_string();
    let words = match t.rsplit_once(" (os error ") {
        Some((words, n)) if n.ends_with(')') => words,
        _ => t.as_str(),
    };
    words.trim_end_matches('.').to_string()
}

/// Writes one file whole, privately, the way [`write_files`] writes an export's files: its new
/// contents beside it first, then in its place in one step. An error names the file, with what
/// to do about the usual cause ([`unwritten`]).
pub(crate) fn write_one(path: &Path, bytes: &[u8]) -> Result<(), AppError> {
    use crate::keys::{replace_staged, replaceable, stage_private};
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    stage_private(path, bytes).map_err(|e| unwritten(&name, Stopped::Writing, e))?;
    if let Err(e) = replaceable(path).and_then(|()| replace_staged(path)) {
        crate::keys::unstage(path);
        return Err(unwritten(&name, Stopped::Replacing, e));
    }
    crate::keys::sync_dir(
        path.parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    );
    Ok(())
}

/// Writes every export into `dir`, each file whole ([`write_files`]): each file's new contents
/// are written beside it first, and no file is replaced before all of them are written, so an
/// export that stops (a full disk, a folder Mizan is not allowed to write to, on Windows a
/// workbook open in Excel) leaves the files an earlier export wrote as they were, and the error
/// says what to do. The files the earlier export of this exam wrote there and this one does not
/// write again are removed, those nobody changed since ([`older_files`]), so that the exports of
/// a key since replaced do not stay beside the current ones; the summary names them. A folder
/// made for `dir` is taken away again when the export fails before it holds anything.
pub fn write_all(p: &ExamProject, dir: &Path) -> Result<ExportSummary, AppError> {
    crate::keys::in_export_dir(dir, || write_exports(p, dir))
}

/// [`write_all`] into `dir`, once checked and made.
fn write_exports(p: &ExamProject, dir: &Path) -> Result<ExportSummary, AppError> {
    let s = &p.session;
    let def = &s.definition;
    let inferred = s.key.as_ref().is_some_and(|k| k.inferred);
    let sfx = if inferred { "-INFERRED" } else { "" };
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let title = if def.course_code.is_empty() {
        def.title.clone()
    } else {
        format!("{} {}", def.course_code, def.title)
    };
    let m = meta(p, &title);
    let t0 = std::time::Instant::now();
    // Item analysis with flag stability (§12.2): the bootstrap job runs here, off the ≤ 50 ms
    // regrade path, so the exported flags carry their stability and low-confidence labels.
    let analytics = p.analytics_with_stability();
    let outcomes = p.outcomes();
    let analysis_ms = t0.elapsed().as_secs_f64() * 1e3;
    if let Some(sc) = &p.scoring
        && let Ok(run) = &sc.run
    {
        let mut table = ResultsTable::from_run(
            m.clone(),
            run,
            &sc.prep.matrix,
            &GradeScale::saudi(),
            &RoundingPolicy::default(),
            &students(p),
        )
        .map_err(rep)?;
        // A sheet scored under the key every version shares declares no version: its form
        // cell is empty ("version not declared"), never the first version's letter.
        let shared: std::collections::BTreeSet<u32> = s
            .booklets
            .iter()
            .filter(|b| b.form_source == FormSource::Shared)
            .map(|b| b.serial)
            .collect();
        for r in table
            .rows
            .iter_mut()
            .filter(|r| shared.contains(&r.booklet))
        {
            r.form.clear();
        }
        // A student the roster does not name: the number read on the sheet, as the identity
        // keeps it (a national ID or a phone number masked), so that the grade the sheet earned
        // can be given to its student by hand.
        if def.roster.is_some() {
            for (bi, b) in s.booklets.iter().enumerate() {
                if let Some(r) = sc
                    .row_of
                    .get(bi)
                    .copied()
                    .flatten()
                    .and_then(|row| table.rows.get_mut(row))
                    && r.student_id.is_none()
                    && !b.identity.read.is_empty()
                {
                    r.id_on_sheet = Some(b.identity.read.clone());
                }
            }
        }
        // Roster students who handed in no sheet: status `absent` (not 0, §10.5), no booklet,
        // no score; never in the Blackboard upload.
        for r in p.absent_students() {
            table.rows.push(omr_report::ResultRow {
                student_id: Some(r.id.clone()),
                id_on_sheet: None,
                name: (!r.name.is_empty()).then(|| r.name.clone()),
                name_ar: (!r.name_ar.is_empty()).then(|| r.name_ar.clone()),
                section: (!r.section.is_empty()).then(|| r.section.clone()),
                booklet: 0,
                form: String::new(),
                status: "absent".into(),
                raw: None,
                max: None,
                percent: None,
                letter: None,
                letter_ar: None,
                gpa5: None,
                gpa4: None,
                passing: None,
                responses: vec![String::new(); table.items.len()],
            });
        }
        files.push((
            format!("results{sfx}.csv"),
            csv_bytes(&with_banner(table.sheet(), inferred))?,
        ));
        let mut x = Vec::new();
        omr_report::write_xlsx(
            &mut x,
            &m,
            &[
                with_banner(table.workbook_sheet(), inferred),
                table.about_sheet(),
            ],
        )
        .map_err(rep)?;
        files.push((format!("results{sfx}.xlsx"), x));
        if let Some(a) = &analytics {
            let ia = ItemAnalysis {
                meta: &m,
                report: a,
                show_key: false,
            };
            files.push((
                format!("item_analysis{sfx}.csv"),
                csv_bytes(&with_banner(ia.items_sheet(), inferred))?,
            ));
            files.push((
                format!("test_stats{sfx}.csv"),
                csv_bytes(&with_banner(ia.tests_sheet(), inferred))?,
            ));
            let mut x = Vec::new();
            omr_report::write_xlsx(
                &mut x,
                &m,
                &[
                    with_banner(ia.items_sheet(), inferred),
                    with_banner(ia.tests_sheet(), inferred),
                    with_banner(ia.flags_sheet(), inferred),
                ],
            )
            .map_err(rep)?;
            files.push((format!("item_analysis{sfx}.xlsx"), x));
        }
        let labels = Tp154Labels::default();
        let tp = Tp154 {
            meta: &m,
            labels: &labels,
            headers: Headers::Both,
        };
        let a1 = outcomes
            .as_ref()
            .map(|o| o.a1.clone())
            .unwrap_or_else(|| crate::outcomes::a1_only(sc));
        files.push((
            format!("tp154_a1{sfx}.csv"),
            csv_bytes(&with_banner(tp.a1_sheet(&a1), inferred))?,
        ));
        let mut sheets = vec![with_banner(tp.a1_sheet(&a1), inferred)];
        if let Some(o) = &outcomes {
            let mut b1 = o.b1.clone();
            b1.draft_watermark |= inferred;
            files.push((
                format!("tp154_b1{sfx}.csv"),
                csv_bytes(&with_banner(tp.b1_csv_sheet(&b1), inferred))?,
            ));
            sheets.push(with_banner(tp.b1_sheet(&b1), inferred));
        }
        let mut x = Vec::new();
        omr_report::write_xlsx(&mut x, &m, &sheets).map_err(rep)?;
        files.push((format!("tp154{sfx}.xlsx"), x));
        let html = HtmlReport {
            results: &table,
            scale: &GradeScale::saudi(),
            test: analytics.as_ref().and_then(|a| a.tests.first()),
            items: analytics.as_ref(),
            show_key: false,
            clos: outcomes.as_ref().map(|o| (&o.result, &o.clos)),
            open_exceptions: Some(s.open_blocking()),
        }
        .render();
        let html = if inferred {
            html.replacen(
                "<body",
                &format!("<!-- {INFERRED_BANNER} --><body"),
                1,
            )
            .replacen(
                "</h1>",
                &format!("</h1><p role=\"alert\" style=\"border:2px solid #b42318;padding:8px;font-weight:700\">{INFERRED_BANNER}</p>"),
                1,
            )
        } else {
            html
        };
        files.push((format!("report{sfx}.html"), html.into_bytes()));
    }
    // Effective key (an unconfirmed key-sheet key is not a key yet: its summary is written
    // instead, for the instructor to confirm).
    if let Some(k) = s.key.as_ref().filter(|_| !s.key_unconfirmed()) {
        let mut out = String::new();
        if inferred {
            out.push_str(INFERRED_BANNER);
            out.push_str("\r\n");
        }
        out.push_str("question");
        let forms: Vec<&String> = if k.shared_items {
            def.forms.iter().take(1).collect()
        } else {
            def.forms.iter().collect()
        };
        for f in &forms {
            out.push(',');
            out.push_str(f);
        }
        // Points per version (`points_A` …) when the versions carry different points.
        let per_form = !k.form_points.is_empty();
        if per_form {
            for f in &forms {
                out.push_str(",points_");
                out.push_str(f);
            }
            out.push_str("\r\n");
        } else {
            out.push_str(",points\r\n");
        }
        for q in 0..usize::from(def.questions) {
            out.push_str(&(q + 1).to_string());
            for (fi, _) in forms.iter().enumerate() {
                out.push(',');
                out.push_str(&k.forms[fi][q].text());
            }
            if per_form {
                for (fi, _) in forms.iter().enumerate() {
                    out.push(',');
                    out.push_str(k.points_of(fi).get(q).map_or("1", String::as_str));
                }
            } else {
                out.push(',');
                out.push_str(k.points.get(q).map_or("1", String::as_str));
            }
            out.push_str("\r\n");
        }
        files.push((format!("key{sfx}.csv"), out.into_bytes()));
    }
    // The key summary of the key sheets (§10.1), with the crops the instructor checks. Its
    // confirming command names the exam's folder, not `dir`: an export folder elsewhere holds no
    // project. An exam kept in memory only has no folder to name.
    if let Some(sum) = p.key_sheet_summary(true) {
        let next = p
            .root()
            .map(|root| {
                format!(
                    "omr key confirm --project {}",
                    shell_arg(&exam_folder(&root))
                )
            })
            .unwrap_or_default();
        files.push((
            crate::keysheet::SUMMARY_FILE.into(),
            crate::keysheet::summary_html(&sum, &next).into_bytes(),
        ));
    }
    let js =
        |v: Value| serde_json::to_vec_pretty(&v).map_err(|e| AppError::Internal(e.to_string()));
    let mut rq = review_json(p);
    rq["banner"] = json!(inferred.then_some(INFERRED_BANNER));
    files.push((format!("review_queue{sfx}.json"), js(rq)?));
    files.push(booklets_file(p)?);
    match blackboard_csv(p, None)? {
        Some(bb) => files.push((BLACKBOARD_FILE.into(), bb)),
        // No upload now (not released, or a later change superseded the release): an upload
        // left from before would carry grades that are no longer the released ones.
        None => remove_stale_uploads(dir)?,
    }
    let mut sm = summary_json(p);
    sm["banner"] = json!(inferred.then_some(INFERRED_BANNER));
    files.push((format!("summary{sfx}.json"), js(sm)?));
    let mut manifest = ExportManifest::new(&m, "grades", true);
    for (name, bytes) in &files {
        manifest.add(name, bytes);
    }
    let signed = signed_manifest(p, &manifest.to_canonical_json())?;
    let removed = older_files(dir, &signed, &files);
    let gone: Vec<&str> = removed.iter().map(String::as_str).collect();
    write_files(dir, &with_manifest(&files, &signed), &gone)
        .map_err(|(name, stopped, e)| unwritten(name, stopped, e))?;
    let mut names: Vec<String> = files.into_iter().map(|(n, _)| n).collect();
    names.push("manifest.json".into());
    Ok(ExportSummary {
        files: names,
        removed,
        manifest_sha384: manifest.sha384_hex(),
        analysis_ms,
        total_ms: t0.elapsed().as_secs_f64() * 1e3,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A printed next command can be pasted as it is, also for a folder with a space (README:
    /// `~/OMR Exams/…`): on Linux and on a Mac such a path is put in single quotes.
    #[test]
    fn next_commands_quote_paths_the_shell_would_split() {
        for p in [Platform::Linux, Platform::MacOs] {
            let arg = |path: &str| shell_arg_for(p, path);
            assert_eq!(arg("out/cs211-midterm_1"), "out/cs211-midterm_1");
            assert_eq!(arg("/home/u/OMR Exams/cs211"), "'/home/u/OMR Exams/cs211'");
            assert_eq!(arg("it's"), r"'it'\''s'");
            assert_eq!(arg(""), ".", "the current folder, not an empty argument");
        }
    }

    /// On Windows a path is printed as it is, its `\` included, unless a shell would split it:
    /// then it is put in double quotes, which Command Prompt and PowerShell both read as one
    /// argument, never in single quotes, which Command Prompt takes for a part of the path.
    #[test]
    fn next_commands_on_windows_quote_with_double_quotes() {
        let arg = |path: &str| shell_arg_for(Platform::Windows, path);
        assert_eq!(
            arg(r"C:\Users\u\out\cs211-midterm_1"),
            r"C:\Users\u\out\cs211-midterm_1"
        );
        assert_eq!(arg(r"C:\اختبارات\cs211"), r"C:\اختبارات\cs211");
        assert_eq!(
            arg(r"C:\Users\u\OMR Exams\cs211"),
            r#""C:\Users\u\OMR Exams\cs211""#
        );
        assert_eq!(arg(r"D:\exams\R&D (2026)"), r#""D:\exams\R&D (2026)""#);
        // a `\` left before the closing quote would make the quote a part of the path
        assert_eq!(arg(r"C:\OMR Exams\"), r#""C:\OMR Exams\\""#);
        // PowerShell reads `a,b` as two arguments and a leading `@` as an operator
        assert_eq!(arg(r"D:\exams\a,b"), r#""D:\exams\a,b""#);
        assert_eq!(arg("@archive"), r#""@archive""#);
        assert_eq!(arg(""), ".", "the current folder, not an empty argument");
    }

    /// A file error says which path it happened on, and stays the file error it was: the same
    /// kind, the same exit code.
    #[test]
    fn a_file_error_names_its_path_and_keeps_its_kind() {
        let e = io_at(
            Path::new("out/no-such-dir/sheets.pdf"),
            std::io::Error::new(std::io::ErrorKind::NotFound, "the system's text"),
        );
        assert_eq!(
            e.to_string(),
            "i/o: out/no-such-dir/sheets.pdf: no such file or folder"
        );
        assert_eq!(e.exit_code(), 8);
        assert!(matches!(e, AppError::Io(e) if e.kind() == std::io::ErrorKind::NotFound));
    }

    /// A file error says what went wrong in words after the path: a file or folder that is not
    /// there, one Mizan is not allowed to use, one already there; any other in the system's words
    /// without its error number ("(os error 32)") or its full stop. It stays the file error it
    /// was: the same kind, the same exit code.
    #[test]
    fn io_at_names_the_file_in_words() {
        use std::io::{Error, ErrorKind};
        let at = Path::new("out/sheets.pdf");
        // the system's numbers for a missing file, a refused access and a file already there
        let (missing, denied, there) = if cfg!(windows) {
            (2, 5, 80)
        } else {
            (2, 13, 17)
        };
        for (code, kind, words) in [
            (missing, ErrorKind::NotFound, "no such file or folder"),
            (
                denied,
                ErrorKind::PermissionDenied,
                "Mizan is not allowed to use it",
            ),
            (
                there,
                ErrorKind::AlreadyExists,
                "a file or folder of that name is already there",
            ),
        ] {
            let e = io_at(at, Error::from_raw_os_error(code));
            assert_eq!(e.to_string(), format!("i/o: out/sheets.pdf: {words}"));
            assert_eq!(e.exit_code(), 8);
            assert!(matches!(&e, AppError::Io(io) if io.kind() == kind), "{e}");
        }
        // a file another program holds (Windows), a folder where a file was expected (others)
        let text = io_at(
            at,
            Error::from_raw_os_error(if cfg!(windows) { 32 } else { 21 }),
        )
        .to_string();
        let words = text
            .strip_prefix("i/o: out/sheets.pdf: ")
            .unwrap_or_else(|| panic!("{text}"));
        assert!(
            !words.is_empty() && !words.contains("(os error") && !words.ends_with('.'),
            "{text}"
        );
    }

    /// An export file that could not be written says what to do about the cause: its new
    /// contents stop on a full disk, or in a folder Mizan may not write to; the file in its place
    /// cannot be replaced while another program holds it open. It stays the file error it was.
    #[test]
    fn an_export_file_that_cannot_be_written_says_what_to_do_about_its_cause() {
        use std::io::ErrorKind;
        let says = |stopped: Stopped, kind: ErrorKind| {
            let e = unwritten("results.xlsx", stopped, kind.into());
            assert_eq!(e.exit_code(), 8);
            assert!(matches!(&e, AppError::Io(io) if io.kind() == kind), "{e}");
            let text = e.to_string();
            assert!(
                text.starts_with("i/o: results.xlsx could not be written ("),
                "{text}"
            );
            text
        };
        for kind in [ErrorKind::StorageFull, ErrorKind::QuotaExceeded] {
            let text = says(Stopped::Writing, kind);
            assert!(
                text.ends_with("); the disk is full: free some space on it"),
                "{text}"
            );
        }
        for kind in [ErrorKind::PermissionDenied, ErrorKind::ReadOnlyFilesystem] {
            let text = says(Stopped::Writing, kind);
            assert!(
                text.ends_with(
                    "); Mizan is not allowed to write to this folder: allow it, or use another \
                     folder"
                ),
                "{text}"
            );
        }
        for kind in [ErrorKind::PermissionDenied, ErrorKind::Other] {
            let text = says(Stopped::Replacing, kind);
            assert!(
                text.ends_with("); if it is open in another program, such as Excel, close it"),
                "{text}"
            );
        }
        let text = says(Stopped::Writing, ErrorKind::NotFound);
        assert!(text.ends_with(')'), "a cause it does not know: {text}");
    }

    /// An export that stops names the copy of a file's new contents only where something stands
    /// in that copy's way: a folder, said as a folder on every system (Windows refuses to write a
    /// file where a folder stands as it refuses one Mizan is not allowed to use), or a copy left
    /// there; the file itself when the disk or the folder would not take its new contents (no
    /// copy is left), and when it could not be replaced or taken away.
    #[test]
    fn an_export_that_stops_names_the_copy_only_where_something_is_in_its_way() {
        use std::io::ErrorKind;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        std::fs::create_dir(dir.join("b.csv.tmp")).unwrap();
        let files: [(&str, &[u8]); 2] = [("a.csv", b"a"), ("b.csv", b"b")];
        let stop = write_files(dir, &files, &[]).unwrap_err();
        assert_eq!((stop.0, stop.1), ("b.csv", Stopped::Writing));
        let names = |e: AppError, name: &str| {
            let text = e.to_string();
            let at = format!("i/o: {}: ", dir.join(name).display());
            assert!(text.starts_with(&at), "{text}");
        };
        let at = |name: &str| dir.join(name).display().to_string();
        assert_eq!(
            stopped_at(dir, stop).to_string(),
            format!("i/o: {}: a folder, not a file", at("b.csv.tmp"))
        );
        // a copy left there that could not be taken away (another program holds it open)
        std::fs::write(dir.join("c.csv.tmp"), b"c").unwrap();
        let e = ErrorKind::AlreadyExists.into();
        assert_eq!(
            stopped_at(dir, ("c.csv", Stopped::Writing, e)).to_string(),
            format!(
                "i/o: {}: a file or folder of that name is already there",
                at("c.csv.tmp")
            )
        );
        // a full disk: no copy of a.csv is left
        let e = ErrorKind::StorageFull.into();
        names(stopped_at(dir, ("a.csv", Stopped::Writing, e)), "a.csv");
        // b.csv itself could not be replaced or taken away
        for stopped in [Stopped::Replacing, Stopped::Removing] {
            let e = ErrorKind::PermissionDenied.into();
            names(stopped_at(dir, ("b.csv", stopped, e)), "b.csv");
        }
    }

    /// A student number typed on an Arabic keyboard is masked as one in ASCII digits is: a run
    /// of seven or more digits, Arabic-Indic, Eastern Arabic-Indic or full-width, even mixed,
    /// keeps its last three digits as they were written.
    #[test]
    fn numbers_in_arabic_indic_digits_are_masked_as_ascii_ones_are() {
        assert_eq!(mask_numbers("scan ٩٣٠٢٧١٨٤٥٦.pdf"), "scan •••••••٤٥٦.pdf");
        assert_eq!(mask_numbers("scan ۹۳۰۲۷۱۸۴۵۶.pdf"), "scan •••••••۴۵۶.pdf");
        assert_eq!(
            mask_numbers("scan ９３０２７１８４５６.pdf"),
            "scan •••••••４５６.pdf"
        );
        assert_eq!(mask_numbers("scan ٩٣٠٢٧١٨.pdf"), "scan ••••٧١٨.pdf");
        assert_eq!(mask_numbers("note 93٠٢٧١٨٤56"), "note •••••••٤56");
        assert_eq!(mask_numbers("سؤال ١٢ من ٢٠٢٦"), "سؤال ١٢ من ٢٠٢٦");
        assert_eq!(mask_numbers("student 9302718456"), "student •••••••456");
    }

    /// The system's words say why a file could not be written; its error number ("(os error
    /// 32)") is left out.
    #[test]
    fn an_export_file_that_cannot_be_written_leaves_the_error_number_out() {
        let e = unwritten(
            "results.csv",
            Stopped::Replacing,
            std::io::Error::from_raw_os_error(2),
        );
        assert!(
            matches!(&e, AppError::Io(io) if io.kind() == std::io::ErrorKind::NotFound),
            "{e}"
        );
        let text = e.to_string();
        assert!(!text.contains("(os error"), "{text}");
        assert!(
            text.starts_with("i/o: results.csv could not be written (")
                && text.ends_with("); if it is open in another program, such as Excel, close it"),
            "{text}"
        );
    }

    /// An export removes only Mizan's own files of an earlier export: those the folder's
    /// manifest lists when it is one of this exam's exports, each as that export wrote it and not
    /// written again now. Never another exam's files, another kind of export's, a file changed
    /// since, a path outside the folder, nor any file when a manifest is unsigned or missing.
    #[test]
    fn an_export_removes_only_the_unchanged_files_of_this_exams_earlier_export() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("exam");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(root.path().join("outside.csv"), "x").unwrap();
        for (name, text) in [
            ("results-INFERRED.csv", "results"),
            ("report-INFERRED.html", "report, with a note"),
            ("review_queue.json", "queue"),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let listed = |name: &str, text: &str| {
            let sha384 = omr_store::jcs::sha384_hex(text.as_bytes());
            json!({"path": name, "sha384": sha384})
        };
        let earlier = |project: &str, purpose: &str| {
            let m = json!({
                "purpose": purpose,
                "files": [
                    listed("results-INFERRED.csv", "results"),
                    listed("report-INFERRED.html", "report"),
                    listed("review_queue.json", "queue"),
                    listed("../outside.csv", "x"),
                ],
                "signature": {"checkpoint": {"project": project}},
            });
            std::fs::write(dir.join("manifest.json"), m.to_string()).unwrap();
        };
        let now = json!({
            "purpose": "grades",
            "files": [],
            "signature": {"checkpoint": {"project": "p1"}},
        })
        .to_string();
        let writes = [("review_queue.json".to_string(), b"queue, again".to_vec())];
        earlier("p1", "grades");
        assert_eq!(
            older_files(&dir, now.as_bytes(), &writes),
            ["results-INFERRED.csv"]
        );
        // another exam's export, or another kind of export, keeps its files
        earlier("p2", "grades");
        assert!(older_files(&dir, now.as_bytes(), &writes).is_empty());
        earlier("p1", "parallel-run");
        assert!(older_files(&dir, now.as_bytes(), &writes).is_empty());
        // an exam without a project store signs no manifest: nothing tells its files apart
        earlier("p1", "grades");
        let unsigned = json!({"purpose": "grades", "files": []}).to_string();
        assert!(older_files(&dir, unsigned.as_bytes(), &writes).is_empty());
        std::fs::remove_file(dir.join("manifest.json")).unwrap();
        assert!(older_files(&dir, now.as_bytes(), &writes).is_empty());
    }

    /// A file of an earlier export that cannot be taken away is named as one, with what to do
    /// about the usual cause; it stays the file error it was.
    #[test]
    fn an_earlier_export_file_that_cannot_be_removed_says_what_to_do() {
        let e = unwritten(
            "results-INFERRED.xlsx",
            Stopped::Removing,
            std::io::ErrorKind::PermissionDenied.into(),
        );
        assert_eq!(e.exit_code(), 8);
        let text = e.to_string();
        assert!(
            text.starts_with(
                "i/o: results-INFERRED.xlsx, written by an earlier export, could not be removed ("
            ) && text.ends_with("); if it is open in another program, such as Excel, close it"),
            "{text}"
        );
    }
}
