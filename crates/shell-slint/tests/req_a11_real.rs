//! A11 against the real core (IMPLEMENTATION.md §1, ADR-001 S7): the synthetic IAU exam
//! (`tests/support/synthetic_exam.rs`, no real data) is graded through omr-app, opened through
//! [`AppBackend`] and reviewed headless through accessible labels: accept a suggestion, choose
//! an answer, mark a blank, decide an identity and a form, undo, while the results view-model
//! follows the rescoring. A second test grades in the background and drives the live Scan
//! screen through `Backend::pump`.
//!
//! Each test runs on its own thread with its own Slint testing platform.

mod support;

use omr_app::ExamProject;
use omr_app::model::ResponseStatus;
use omr_model::Response;
use shell_slint::app_backend::{AppBackend, GradeRequest, JobEvent, run_grading};
use shell_slint::backend::{Backend, Decision, ExamId, ItemId, Lane, ReviewAction, ReviewKind};
use shell_slint::ui::{
    App, AppWindow, ExamsVM, OutcomesVM, Page, RemarkVM, ResultsVM, ReviewVM, ScanVM, SetupVM,
};
use slint::{ComponentHandle, Model};
use std::path::Path;
use std::time::{Duration, Instant};
use support::a11::{
    all_texts, by_label, click, key, one, said_in_bar, selected_queue_row, settle, tab, undo_label,
    with_prefix,
};
use support::harness::{Harness, grade, harness, harness_for, held_spawner, run_held, settle_card};
use support::synthetic_exam::{self as synth, MIDTERM};

impl Harness {
    fn open_items(&self) -> u32 {
        let q = self.app.borrow().review_queue(&self.exam, Lane::Marks);
        q.lanes.iter().map(|l| l.open).sum()
    }

    fn item(&self, id: ItemId) -> shell_slint::backend::ReviewItem {
        self.app
            .borrow()
            .review_item(&self.exam, id)
            .expect("the item")
    }

    fn mean(&self) -> f64 {
        self.app
            .borrow()
            .results(&self.exam)
            .expect("results")
            .stats
            .mean_pct
    }

    fn last(&self) -> (ReviewAction, bool) {
        let h = self.app.borrow().review_history(&self.exam);
        let r = h.last().expect("a recorded decision");
        (r.action.clone(), r.undone)
    }

    /// The booklet (session index) and question (0-based) of a mark item, from the core.
    fn subject(&self, id: ItemId) -> (usize, usize) {
        self.app
            .borrow()
            .with_project(&self.exam, |p| {
                let it = p.session.review.item(id.0).expect("item");
                (
                    it.booklet.expect("booklet"),
                    usize::from(it.question.expect("question")),
                )
            })
            .expect("project")
    }

    /// The booklet's current response and status, and its percentage in the score run.
    fn booklet(&self, bi: usize, q: usize) -> (Response, ResponseStatus, f64) {
        self.app
            .borrow()
            .with_project(&self.exam, |p| {
                let qs = &p.session.booklets[bi].questions[q];
                let sc = p.scoring.as_ref().expect("scoring");
                let run = sc.run.as_ref().expect("score run");
                let row = sc.row_of[bi].expect("booklet scored");
                let pct = run.students[row]
                    .final_pct
                    .as_ref()
                    .map_or(f64::NAN, |x| *x.numer() as f64 / *x.denom() as f64);
                (qs.current.clone(), qs.status, pct)
            })
            .expect("project")
    }

    /// Chooses `d` by its chip's accessible label and commits it with the Accept button, whose
    /// label names the choice (`word`). An override of the suggestion first needs a reason
    /// (§13.4), picked by its label too. Returns the reason.
    fn choose_and_accept(&self, chip: &str, word: &str, d: Decision) -> Option<String> {
        let id = self.shell.current_item().expect("an item");
        let it = self.item(id);
        let suggested = it.suggestion.as_ref().map(|s| s.decision) == Some(d);
        let label = if suggested {
            format!("{chip}, suggested")
        } else {
            chip.to_string()
        };
        one(&self.ui, &label).invoke_accessible_default_action();
        assert_eq!(self.shell.pending(), Some(d));
        let mut reason = None;
        if self.app.borrow().needs_reason(&self.exam, id, d) {
            // the commit waits for a reason; the item's family codes are offered first
            let wait = one(&self.ui, "Choose a reason");
            assert_eq!(wait.accessible_enabled(), Some(false));
            let code = it.reasons.first().expect("reason codes").clone();
            one(&self.ui, &format!("Reason: {}", words(&code))).invoke_accessible_default_action();
            reason = Some(code);
        }
        one(&self.ui, &format!("Accept {word}")).invoke_accessible_default_action();
        reason
    }
}

fn letter(o: u8) -> String {
    char::from(b'A' + o).to_string()
}

/// The Accept button's label with nothing chosen: it names the suggestion it records.
fn accept_suggestion(ui: &AppWindow) -> String {
    format!("Accept {}", ui.global::<ReviewVM>().get_suggestion_word())
}

/// A reason code as the chip shows it: "AMBIGUOUS_MARK" → "Ambiguous mark", "ID_CORRECTION" →
/// "ID correction".
fn words(code: &str) -> String {
    let lower = code
        .to_lowercase()
        .split('_')
        .map(|w| if w == "id" { "ID" } else { w })
        .collect::<Vec<_>>()
        .join(" ");
    let mut c = lower.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

#[test]
fn req_a11_real_backend_review_flow_rescores_results() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11-reviewer").expect("open");
    let h = harness(app);
    let ui = &h.ui;

    // the dashboard row is the graded exam; the review tab names the open items
    let results0 = h.app.borrow().results(&h.exam).expect("results");
    assert_eq!(results0.stats.students, MIDTERM.sheets as u32);
    assert_eq!(results0.stats.roster, MIDTERM.sheets as u32 + 2);
    // item analysis (§12.2): the planted mis-key (form A Q12: nobody chose the printed key, the
    // top group prefers the taught answer) is flagged with high confidence by the
    // flag-stability job, and its row comes first; any flag of low confidence reads
    // "(proposed)" in gold, after the high-confidence ones
    let planted = results0
        .items
        .iter()
        .find(|i| i.label == format!("A-Q{:02}", synth::MISKEY_Q + 1))
        .expect("form A Q12");
    let flag = planted.flags.first().expect("flagged");
    assert!(
        matches!(flag.code.as_deref(), Some("SCO-001" | "SCO-002")),
        "{flag:?}"
    );
    assert!(
        matches!(&flag.stability, shell_slint::backend::FlagStability::High { share: Some(s), .. } if *s >= 0.5),
        "{flag:?}"
    );
    tab(ui, "Results").invoke_accessible_default_action();
    let rows = ui.global::<ResultsVM>().get_items();
    let first = rows.row_data(0).expect("an item row");
    assert!(
        first.label.starts_with("A-Q12,")
            && first.label.contains("SCO-00")
            && first.label.contains("high confidence: fires in"),
        "{}",
        first.label
    );
    let mut seen_low = false;
    for r in rows.iter() {
        if r.stability_kind == 2 {
            seen_low = true;
            assert!(r.flag.ends_with("(proposed)"), "{}", r.flag);
        } else if seen_low && r.stability_kind == 1 {
            panic!("a high-confidence flag after a proposed one: {}", r.label);
        }
    }
    let open0 = h.open_items();
    assert!(open0 >= 10, "the synthetic mix leaves review work: {open0}");
    tab(ui, &format!("Review, {open0} open")).invoke_accessible_default_action();
    assert_eq!(ui.global::<App>().get_page(), Page::Review);
    assert_eq!(h.shell.lane(), Lane::Marks);
    let first = h.shell.current_item().expect("the first marks item");
    assert!(
        selected_queue_row(ui).contains("MRK-001"),
        "{}",
        selected_queue_row(ui)
    );
    // the frame shows the real crop with the engine's overlays and its text summary
    let it = h.item(first);
    assert_eq!(it.kind, ReviewKind::Mark);
    assert_eq!(it.bubbles.len(), usize::from(synth::OPTIONS));
    assert!(
        it.crop.width > 100 && it.crop.rgba.len() == (it.crop.width * it.crop.height * 4) as usize
    );
    assert!(
        it.original.is_none(),
        "no separate original crop is invented"
    );
    let summary = with_prefix(ui, "Item summary: Question ");
    assert_eq!(summary.len(), 1, "one text summary of the item");

    // 1. accept the engine's suggestion
    let sugg = it.suggestion.as_ref().expect("a suggestion").decision;
    let (b1, q1) = h.subject(first);
    let mean_before = h.mean();
    let (_, _, pct_before) = h.booklet(b1, q1);
    one(ui, &accept_suggestion(ui)).invoke_accessible_default_action();
    assert_eq!(
        h.last(),
        (
            ReviewAction::Resolve {
                decision: sugg,
                accepted_suggestion: true,
                note: String::new(),
            },
            false
        )
    );
    let (resp, status, pct_after) = h.booklet(b1, q1);
    assert_eq!(status, ResponseStatus::Confirmed);
    assert_eq!(
        resp,
        match sugg {
            Decision::Option(o) => Response::Single(o),
            Decision::Blank => Response::Blank,
            other => panic!("unexpected suggestion {other:?}"),
        }
    );
    // the run was rescored: the class mean moved by exactly this booklet's change
    let n = f64::from(h.app.borrow().results(&h.exam).unwrap().stats.students);
    assert!(((h.mean() - mean_before) * n - (pct_after - pct_before)).abs() < 1e-9);
    assert_eq!(h.open_items(), open0 - 1);
    assert_ne!(h.shell.current_item(), Some(first), "the queue advanced");

    // 2. choose an answer: the keyed option of this booklet's form, by its chip label
    let second = h.shell.current_item().expect("a second item");
    let it2 = h.item(second);
    assert_eq!(it2.kind, ReviewKind::Mark);
    let form = usize::from(it2.form.as_bytes()[0] - b'A');
    let keyed = synth::key(&MIDTERM, form, it2.question as u16 - 1);
    let (b2, q2) = h.subject(second);
    let (_, status, pct_before) = h.booklet(b2, q2);
    assert_eq!(
        status,
        ResponseStatus::Pending,
        "a pending question is not yet scored"
    );
    let mean_before = h.mean();
    let reason = h.choose_and_accept(&letter(keyed), &letter(keyed), Decision::Option(keyed));
    assert!(matches!(
        h.last().0,
        ReviewAction::Resolve { decision: Decision::Option(o), .. } if o == keyed
    ));
    // an override carries its reason into the audited record
    let recorded = h
        .app
        .borrow()
        .review_history(&h.exam)
        .last()
        .unwrap()
        .reason
        .clone();
    assert_eq!(recorded, reason);
    let (resp, _, pct_after) = h.booklet(b2, q2);
    assert_eq!(resp, Response::Single(keyed));
    // one more correct answer of 30 (1 point each): +100/30 percentage points
    assert!(
        (pct_after - pct_before - 100.0 / f64::from(synth::QUESTIONS)).abs() < 1e-9,
        "{pct_before} → {pct_after}"
    );
    assert!(((h.mean() - mean_before) * n - (pct_after - pct_before)).abs() < 1e-9);

    // 3. mark a blank
    let third = h.shell.current_item().expect("a third item");
    let (b3, q3) = h.subject(third);
    let (resp3_before, _, _) = h.booklet(b3, q3);
    let mean_before_blank = h.mean();
    h.choose_and_accept("Blank", "Blank", Decision::Blank);
    assert!(matches!(
        h.last().0,
        ReviewAction::Resolve {
            decision: Decision::Blank,
            ..
        }
    ));
    assert_eq!(h.booklet(b3, q3).0, Response::Blank);
    assert_eq!(h.open_items(), open0 - 3);

    // 4. undo the blank: a compensating event re-opens the item, which is shown again
    one(ui, &undo_label()).invoke_accessible_default_action();
    assert!(h.last().1, "the latest event is marked undone");
    assert_eq!(h.shell.current_item(), Some(third));
    let (resp, status, _) = h.booklet(b3, q3);
    assert_eq!((resp, status), (resp3_before, ResponseStatus::Pending));
    assert!((h.mean() - mean_before_blank).abs() < 1e-9);
    assert_eq!(h.open_items(), open0 - 2);

    // 5. identity: the booklet whose number is not on the roster
    one(
        ui,
        &format!("Identity, {}", {
            let q = h.app.borrow().review_queue(&h.exam, Lane::Identity);
            q.groups.iter().map(|g| g.items.len()).sum::<usize>()
        }),
    )
    .invoke_accessible_default_action();
    assert_eq!(h.shell.lane(), Lane::Identity);
    let ids = h.app.borrow().review_queue(&h.exam, Lane::Identity);
    let stranger = ids
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.detail.contains("not on roster"))
        .map(|i| i.id)
        .expect("the not-on-roster booklet");
    h.shell.select_item(Some(stranger));
    let ev = h.item(stranger).identity.expect("identity evidence");
    assert!(
        !ev.candidates.is_empty(),
        "nearest roster students are listed"
    );
    assert!(
        ev.candidates
            .iter()
            .all(|c| c.national_id_masked.is_empty())
    );
    // a near-zero roster match is listed, never the one-key default (Enter must not assign a
    // number that is not on the roster to somebody else)
    if ev.candidates[0].posterior < 0.5 {
        assert!(h.item(stranger).suggestion.is_none());
        assert_eq!(
            one(ui, "Choose a candidate").accessible_enabled(),
            Some(false)
        );
    }
    h.choose_and_accept("Not on roster", "not on roster", Decision::NotOnRoster);
    assert!(matches!(
        h.last().0,
        ReviewAction::Resolve {
            decision: Decision::NotOnRoster,
            ..
        }
    ));
    // the duplicate decision has no counterpart in the core: refused with remediation
    let other = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .map(|i| i.id)
        .next();
    if let Some(other) = other {
        let err = h
            .app
            .borrow_mut()
            .apply(
                &h.exam,
                other,
                ReviewAction::Resolve {
                    decision: Decision::Duplicate,
                    accepted_suggestion: false,
                    note: String::new(),
                },
            )
            .unwrap_err();
        assert!(err.to_string().contains("choose the student"), "{err}");
    }

    // 6. scoring: the booklet whose version bubble is blank takes the inferred form
    h.shell.set_lane(Lane::Scoring);
    h.shell.navigate(Page::Review);
    let forms = h.app.borrow().review_queue(&h.exam, Lane::Scoring);
    let inferred = forms
        .groups
        .iter()
        .find(|g| g.code == "SCO-005")
        .and_then(|g| g.items.first())
        .map(|i| i.id)
        .expect("the SCO-005 booklet");
    h.shell.select_item(Some(inferred));
    let fi = h.item(inferred);
    assert_eq!(fi.kind, ReviewKind::Form);
    let printed: Vec<&str> = fi.bubbles.iter().map(|b| b.label.as_str()).collect();
    assert_eq!(
        &printed[..2],
        ["A", "B"],
        "version bubbles carry printed letters"
    );
    one(ui, &accept_suggestion(ui)).invoke_accessible_default_action();
    let form_of = h.app.borrow().with_project(&h.exam, |p| {
        let it = p.session.review.item(inferred.0).unwrap();
        p.session.booklets[it.booklet.unwrap()].form_source
    });
    assert_eq!(form_of, Some(omr_app::model::FormSource::Reviewed));

    // the results view-model equals a full rebuild from the saved project, and the screen
    // prints it
    let live = h.app.borrow().results(&h.exam).expect("results");
    let rebuilt = ExamProject::open_read_only(&built.project)
        .expect("reopen")
        .results_vm()
        .expect("results");
    assert!((live.stats.mean_pct - rebuilt.mean_pct).abs() < 1e-9);
    assert_eq!(live.stats.students, rebuilt.students);
    assert_eq!(live.histogram.counts, rebuilt.histogram);
    tab(ui, "Results").invoke_accessible_default_action();
    assert_eq!(
        ui.global::<ResultsVM>().get_mean().to_string(),
        format!("{:.1}", live.stats.mean_pct)
    );
    assert_eq!(
        ui.global::<ResultsVM>().get_open_errors().to_string(),
        live.stats.open_errors.to_string()
    );
    // accepted, chosen, identity and form; the blank was undone
    assert_eq!(ui.global::<ReviewVM>().get_resolved(), 4);

    // 7. release (§13.4): refused while items are open; every remaining item settled with the
    // engine's proposal (or the plain answer of its kind), then released through the
    // confirmation bar; the Blackboard upload is written only now
    assert!(!ui.global::<ResultsVM>().get_blackboard_ready());
    for lane in [Lane::Marks, Lane::Identity, Lane::Capture, Lane::Scoring] {
        loop {
            let q = h.app.borrow().review_queue(&h.exam, lane);
            let Some(id) = q.groups.iter().flat_map(|g| &g.items).map(|i| i.id).next() else {
                break;
            };
            let it = h.item(id);
            let decision = match (&it.suggestion, it.kind) {
                (Some(s), _) => s.decision,
                (None, ReviewKind::Mark) => Decision::Blank,
                (None, ReviewKind::Identity) => Decision::NotOnRoster,
                (None, _) => Decision::Acknowledge,
            };
            h.app
                .borrow_mut()
                .apply(
                    &h.exam,
                    id,
                    ReviewAction::Resolve {
                        decision,
                        accepted_suggestion: it.suggestion.is_some(),
                        note: String::new(),
                    },
                )
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }
    h.shell.navigate(Page::Results);
    one(ui, "Release results…").invoke_accessible_default_action();
    assert!(ui.global::<ResultsVM>().get_release_open());
    one(ui, "Release").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("Results released"), "{msg}");
    // released: the bar closes, the screen says so, and nothing invites a second release; the
    // button names every change that supersedes the release, a new roster among them
    assert!(!ui.global::<ResultsVM>().get_release_open());
    one(ui, "Released");
    let again = one(ui, "Release results…");
    assert_eq!(again.accessible_enabled(), Some(false));
    assert_eq!(
        again.accessible_description().unwrap_or_default(),
        "Already released. A review decision, a key change, a new roster or added scans allow \
         releasing again."
    );
    // the drawer of a released exam: no second person signs a later change here (the
    // two-person rule is off); release again after one. The key in force is a check.
    h.shell.refresh_all();
    let drawer = ui.global::<ExamsVM>().get_drawer();
    assert_eq!(drawer.callout_title, "Released");
    assert!(
        !drawer.callout_text.contains("four-eyes") && drawer.callout_text.contains("release again"),
        "{}",
        drawer.callout_text
    );
    assert!(drawer.key_ok, "{}", drawer.key_status);
    assert!(built.exam_dir.join("blackboard_grade_center.csv").exists());
    // exports from Results: the Blackboard grade-center upload into an existing column,
    // then every export; only usernames and scores leave, never names
    one(ui, "Export…").invoke_accessible_default_action();
    assert!(ui.global::<ResultsVM>().get_export_open());
    assert!(ui.global::<ResultsVM>().get_blackboard_ready());
    one(ui, "Blackboard column ID (optional)").set_accessible_value("835932");
    one(ui, "Write Blackboard CSV").invoke_accessible_default_action();
    let bb = std::fs::read_to_string(built.exam_dir.join("blackboard_grade_center.csv"))
        .expect("the Blackboard upload");
    let header = bb.lines().next().expect("a header");
    assert!(
        header.contains("\"Username\"") && header.ends_with("|835932\""),
        "{header}"
    );
    assert!(bb.lines().count() > 1, "final results are in the upload");
    for r in synth::roster(&MIDTERM) {
        assert!(!bb.contains(&r.name) && !bb.contains(&r.name_ar));
    }
    assert!(
        ui.global::<App>()
            .get_message()
            .contains("blackboard_grade_center.csv")
    );
    one(ui, "Write all exports").invoke_accessible_default_action();
    settle();
    assert!(built.exam_dir.join("results.csv").exists());
    assert!(built.exam_dir.join("tp154.xlsx").exists());
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("tp154.xlsx") && msg.contains("Blackboard"),
        "{msg}"
    );
}

/// A release is recorded before its exports are written: when only the exports fail (on
/// Windows, results.csv open in Excel), the window says the results are released, why the
/// exports were not written and what to do, in the Exports bar opened to write them again.
#[test]
fn req_a11_real_a_release_whose_exports_fail_is_said_released() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11-reviewer").expect("open");
    let h = harness(app);
    let ui = &h.ui;
    resolve_everything(&h);
    // a folder stands in for a results file another program keeps open
    let results = built.exam_dir.join("results.csv");
    let _ = std::fs::remove_file(&results);
    std::fs::create_dir(&results).expect("stand-in");
    h.shell.navigate(Page::Results);
    click(ui, &one(ui, "Release results…"));
    click(ui, &one(ui, "Release"));
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.starts_with("Results released (key version ")
            && msg.contains(". The exports were not written: results.csv could not be written (")
            && msg.ends_with(", then press Write all exports"),
        "{msg}"
    );
    assert!(
        h.app
            .borrow()
            .with_project(&h.exam, |p| p.session.released())
            == Some(true)
    );
    let rs = ui.global::<ResultsVM>();
    assert!(!rs.get_release_open(), "released: the bar closes");
    assert!(
        rs.get_export_open(),
        "the Exports bar is open to write them again"
    );
    said_in_bar(ui, &msg);
    assert_eq!(
        format!("{:?}", ui.global::<App>().get_message_tone()),
        "Warning"
    );
    one(ui, "Released");
}

/// A release whose exports take away the files of the exam's earlier export, those of the
/// inferred key the instructor's key replaced, names them after where the exports went: three
/// of them, then how many more.
#[test]
fn req_a11_real_a_release_names_the_earlier_exports_it_removed() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let built = synth::build(&spec, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11-reviewer").expect("open");
    let h = harness(app);
    let ui = &h.ui;
    let files = || -> Vec<String> {
        std::fs::read_dir(&built.exam_dir)
            .expect("the exam's folder")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()
    };
    // the exports of the inferred key, then the instructor's key in its place
    h.app.borrow_mut().export(&h.exam).expect("the exports");
    let before = files();
    let mut csv = "question,A,B\n".to_string();
    for q in 0..synth::QUESTIONS {
        csv.push_str(&format!(
            "{},{},{}\n",
            q + 1,
            char::from(b'A' + synth::key(&spec, 0, q)),
            char::from(b'A' + synth::key(&spec, 1, q))
        ));
    }
    let key = dir.path().join("key.csv");
    std::fs::write(&key, csv).expect("key file");
    h.app
        .borrow_mut()
        .replace_key(&h.exam, &key)
        .expect("the key replaced");
    resolve_everything(&h);
    h.shell.navigate(Page::Results);
    click(ui, &one(ui, "Release results…"));
    click(ui, &one(ui, "Release"));
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.starts_with("Results released (key version "), "{msg}");
    let after = files();
    let gone: Vec<String> = before.into_iter().filter(|f| !after.contains(f)).collect();
    assert!(
        gone.len() > 3 && gone.iter().all(|f| f.contains("-INFERRED")),
        "{gone:?}"
    );
    let list = msg
        .split_once("; removed from the earlier export: ")
        .map(|(_, list)| list)
        .unwrap_or_else(|| panic!("{msg}"));
    let more = format!(" and {} more", gone.len() - 3);
    let shown = list.strip_suffix(&more).unwrap_or_else(|| panic!("{msg}"));
    let shown: Vec<&str> = shown.split(", ").collect();
    assert_eq!(shown.len(), 3, "{msg}");
    for f in shown {
        assert!(
            gone.iter().any(|g| g == f),
            "{f} was not taken away: {gone:?}"
        );
    }
}

#[test]
fn req_a11_real_backend_accept_follows_the_choices_of_a_version_item() {
    // A version item offers no blank, multi or unreadable chip, and the row they sit in stayed
    // in the decision pane, empty: it took the pane's spare height, and Accept stood some 200 px
    // below the version letters.
    use i_slint_backend_testing::ElementHandle;
    use support::a11::settle;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "version-item",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    h.shell.set_lane(Lane::Scoring);
    h.shell.navigate(Page::Review);
    let inferred = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Scoring)
        .groups
        .iter()
        .find(|g| g.code == "SCO-005")
        .and_then(|g| g.items.first())
        .map(|i| i.id)
        .expect("the SCO-005 booklet");
    h.shell.select_item(Some(inferred));
    assert_eq!(h.item(inferred).kind, ReviewKind::Form);
    assert_eq!(ui.global::<ReviewVM>().get_specials().row_count(), 0);
    // how far below the version chips Accept stands, in each window
    let gaps: Vec<String> = [(1440.0, 900.0), (1280.0, 800.0)]
        .into_iter()
        .filter_map(|(width, height)| {
            ui.window().set_size(slint::LogicalSize::new(width, height));
            settle();
            // the version letters are the item's only answer chips
            let chips: Vec<_> =
                ElementHandle::find_by_element_type_name(ui, "OptionChip").collect();
            assert!(!chips.is_empty(), "the version chips are shown");
            let chips_bottom = chips
                .iter()
                .map(|c| c.absolute_position().y + c.size().height)
                .fold(f32::MIN, f32::max);
            let gap = one(ui, &accept_suggestion(ui)).absolute_position().y - chips_bottom;
            (!(0.0..=24.0).contains(&gap)).then(|| format!("{width}x{height}: {gap:.0} px"))
        })
        .collect();
    assert!(
        gaps.is_empty(),
        "Accept stands far below the version chips: {gaps:?}"
    );
}

#[test]
fn req_a11_real_backend_a_version_item_asks_which_version_in_words() {
    // A booklet whose version bubbles are blank has nothing marked there, yet its version letters
    // stood under "What is marked?"; its suggestion named the core's rule ("form inference"); and
    // its summary went on in lower case after a full stop ("… are blank. version A -75.4 nats").
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "version-summary",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    h.shell.set_lane(Lane::Scoring);
    h.shell.navigate(Page::Review);
    let inferred = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Scoring)
        .groups
        .iter()
        .find(|g| g.code == "SCO-005")
        .and_then(|g| g.items.first())
        .map(|i| i.id)
        .expect("the SCO-005 booklet");
    h.shell.select_item(Some(inferred));
    settle();
    assert_eq!(h.item(inferred).kind, ReviewKind::Form);
    let texts = all_texts(ui);
    let mut asked: Vec<&String> = texts.iter().filter(|t| t.ends_with('?')).collect();
    asked.sort();
    asked.dedup();
    assert!(
        asked.iter().any(|t| *t == "WHICH VERSION IS THIS BOOKLET?")
            && !asked.iter().any(|t| *t == "WHAT IS MARKED?"),
        "{asked:?}"
    );
    let mut rule: Vec<&String> = texts
        .iter()
        .filter(|t| t.contains("form inference"))
        .collect();
    rule.sort();
    rule.dedup();
    assert!(rule.is_empty(), "{rule:?}");
    let summary = with_prefix(ui, "Item summary: ");
    let (label, _) = summary.first().expect("the item's summary");
    let text = label.strip_prefix("Item summary: ").unwrap_or_default();
    for sentence in text.split(". ").skip(1) {
        assert!(
            !sentence.starts_with(char::is_lowercase),
            "{sentence:?} starts in lower case: {text:?}"
        );
    }
    assert!(text.contains("Version A"), "{text:?}");
}

#[test]
fn req_a11_real_backend_a_version_items_suggestion_stays_inside_its_card() {
    // The line that says where a suggestion comes from is never cut or wrapped: drawn with real
    // fonts, a longer name for the rule that infers a booklet's version ran past the card's edge
    // (243 px of text where the card leaves 216), over the pane beside it.
    use shell_slint::screenshot;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "version-card",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11").expect("open");
    let (h, window) = drawn(app, 1440, 900);
    let ui = &h.ui;
    h.shell.set_lane(Lane::Scoring);
    h.shell.navigate(Page::Review);
    let inferred = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Scoring)
        .groups
        .iter()
        .find(|g| g.code == "SCO-005")
        .and_then(|g| g.items.first())
        .map(|i| i.id)
        .expect("the SCO-005 booklet");
    h.shell.select_item(Some(inferred));
    let inset = ui.global::<shell_slint::ui::Theme>().get_space_lg();
    let mut found = Vec::new();
    for (width, height) in [(1440, 900), (1280, 800)] {
        window.set_size(slint::PhysicalSize::new(width, height));
        screenshot::capture(&window);
        let cards = with_prefix(ui, "Suggestion ");
        let (label, card) = cards.first().expect("the suggestion card");
        let right = card.absolute_position().x + card.size().width - inset;
        for t in card.query_descendants().match_type_name("Text").find_all() {
            let end = t.absolute_position().x + t.size().width;
            if end > right + 0.5 {
                found.push(format!(
                    "{width}x{height}: a text ends at {end:.0}, past {right:.0}, in {label:?}"
                ));
            }
        }
    }
    found.dedup();
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn req_a11_real_backend_a_long_name_leaves_the_posterior_in_the_candidate_row() {
    // The first line of a candidate row gave the name all the width it asked for: a long name
    // pushed the posterior past the row's right edge, over the pane's border and off the
    // window. The roster here has invented four-part names, in both scripts.
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "long-names",
        ..MIDTERM
    };
    let mut def = synth::definition(&spec);
    for s in def.roster.iter_mut().flatten() {
        s.name = s.name.replacen(' ', " Abdulmohsen Bin Abdulaziz ", 1);
        s.name_ar = s.name_ar.replacen(' ', " عبدالمحسن بن عبدالعزيز ", 1);
    }
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("long-names/project.omrproj");
    grade(&def, &scans, &project);
    let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
    let ui = &h.ui;
    h.shell.set_lane(Lane::Identity);
    h.shell.navigate(Page::Review);
    let listed = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .map(|i| i.id)
        .find(|&id| {
            h.item(id)
                .identity
                .is_some_and(|e| !e.candidates.is_empty())
        })
        .expect("an identity item with roster candidates");
    h.shell.select_item(Some(listed));
    for (width, height) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        let rows = with_prefix(ui, "Candidate ");
        assert!(!rows.is_empty(), "the candidates are listed");
        for (label, row) in rows {
            assert!(label.contains("Abdulmohsen"), "{label}");
            let (p, s) = (row.absolute_position(), row.size());
            let texts = row.query_descendants().match_inherits("Text").find_all();
            for t in &texts {
                let (x, w) = (t.absolute_position().x, t.size().width);
                let (y, h) = (t.absolute_position().y, t.size().height);
                assert!(
                    x >= p.x - 0.5
                        && x + w <= p.x + s.width + 0.5
                        && y >= p.y - 0.5
                        && y + h <= p.y + s.height + 0.5,
                    "{width}x{height}, {label}: a text at ({x:.0}, {y:.0}) {w:.0}x{h:.0} leaves \
                     the row at ({:.0}, {:.0}) {:.0}x{:.0}",
                    p.x,
                    p.y,
                    s.width,
                    s.height
                );
            }
            // the first line: the key, the name and the posterior; the name takes what the
            // posterior leaves, and is not cut down to its ellipsis
            let top = texts
                .iter()
                .map(|t| t.absolute_position().y)
                .fold(f32::MAX, f32::min);
            let mut line: Vec<(f32, f32)> = texts
                .iter()
                .filter(|t| t.absolute_position().y < top + 8.0)
                .map(|t| (t.absolute_position().x, t.size().width))
                .collect();
            line.sort_by(|a, b| a.0.total_cmp(&b.0));
            assert_eq!(line.len(), 3, "{label}: {line:?}");
            assert!(
                line[1].1 >= 64.0,
                "{width}x{height}, {label}: the name is {:.0} px wide",
                line[1].1
            );
            // the Arabic name has the line below to itself
            let arabic = row
                .query_descendants()
                .match_id("CandidateRow::name-ar")
                .find_all();
            assert_eq!(arabic.len(), 1, "{width}x{height}, {label}: no Arabic name");
            assert!(
                arabic[0].absolute_position().y >= top + 8.0,
                "{width}x{height}, {label}: the Arabic name shares the first line"
            );
        }
    }
}

/// The card of what the channels read gave an unresolved identity in the core's own account:
/// its best hypothesis, a gap in nats against G_∅, a logit against L_id, a margin against τ_m.
/// Each says in a sentence of words what Mizan found, and a student number no roster entry
/// matches says just that.
#[test]
fn req_a11_real_backend_an_identity_says_what_was_read_in_words() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    h.shell.set_lane(Lane::Identity);
    h.shell.navigate(Page::Review);
    let items: Vec<(ItemId, String)> = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .filter(|i| i.kind == ReviewKind::Identity)
        .map(|i| (i.id, i.detail.clone()))
        .collect();
    assert!(!items.is_empty(), "the exam has identities to decide");
    let mut not_listed = None;
    for (id, detail) in &items {
        assert!(h.item(*id).identity.is_some(), "{detail}: no evidence");
        h.shell.select_item(Some(*id));
        settle();
        let said = rv.get_hypothesis().to_string();
        assert!(said.starts_with(char::is_uppercase), "{detail}: {said:?}");
        for w in ["hypothesis", " nat", "logit", "τ", "G_∅", "[", "→"] {
            assert!(!said.contains(w), "{detail}: {said:?} says {w:?}");
        }
        if detail.contains("not on roster") {
            not_listed = Some(said);
        }
    }
    assert_eq!(
        not_listed.as_deref(),
        Some("No student on the roster matches the number read")
    );
}

fn jpeg(img: &image::GrayImage, path: &Path) {
    let bytes = omr_sim::capture::encode_jpeg(img, 88, 200).expect("jpeg");
    std::fs::write(path, bytes).expect("write scan");
}

#[test]
fn req_a11_real_backend_adds_scans_from_the_scan_screen() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        folder: "append-quiz",
        ..MIDTERM
    };
    // day 1: sheets 0–4; day 2: sheets 5–7 (sheet 7 scanned in portrait) and a blank back
    let all = synth::write_scans(&spec, &dir.path().join("all"));
    let (day1, day2) = (dir.path().join("day1"), dir.path().join("day2"));
    for d in [&day1, &day2] {
        std::fs::create_dir_all(d).expect("folder");
    }
    for k in 0..spec.sheets {
        let name = format!("scan-{k:03}.jpg");
        let to = if k < 5 { &day1 } else { &day2 };
        std::fs::rename(all.join(&name), to.join(&name)).expect("move scan");
    }
    let last = day2.join("scan-007.jpg");
    let page = image::load_from_memory(&std::fs::read(&last).expect("scan"))
        .expect("decode")
        .to_luma8();
    jpeg(&image::imageops::rotate90(&page), &last);
    let (w, hgt) = page.dimensions();
    let blank = image::GrayImage::from_fn(w, hgt, |x, y| {
        image::Luma([243 + ((x * 7 + y * 13) % 5) as u8])
    });
    jpeg(&blank, &day2.join("scan-008-back.jpg"));
    let project = dir.path().join("append-quiz/project.omrproj");
    grade(&synth::definition(&spec), &day1, &project);

    let (spawn, held) = held_spawner();
    let mut app = AppBackend::project(&project, "principal:a11").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    // one decision before the batch: it carries over
    h.shell.navigate(Page::Review);
    let decided = h.shell.current_item().expect("an item on day 1");
    let (bk, q) = h.subject(decided);
    let page_of = |h: &Harness, bk: usize| {
        h.app
            .borrow()
            .with_project(&h.exam, |p| {
                let b = &p.session.booklets[bk];
                p.session.pages[b.pages[0]].page_id.clone()
            })
            .expect("project")
    };
    let first_page = page_of(&h, bk);
    one(ui, &accept_suggestion(ui)).invoke_accessible_default_action();
    let before = h.app.borrow().review_history(&h.exam).len();
    assert_eq!(before, 1);

    // the Scan screen: Add scans…, the folder, Add and regrade
    tab(ui, "Scan").invoke_accessible_default_action();
    let sc = ui.global::<ScanVM>();
    assert!(!sc.get_pausable(), "a file import has no Pause or Stop");
    assert!(with_prefix(ui, "Pause").is_empty());
    assert!(sc.get_can_add());
    one(ui, "Add scans…").invoke_accessible_default_action();
    assert!(sc.get_add_open());
    one(ui, "Scan files or folders to add").set_accessible_value(day2.display().to_string());
    one(ui, "Add and regrade").invoke_accessible_default_action();
    // handed over: the exam is closed while the worker grades, and every command waits
    assert!(h.app.borrow().grading_in_progress());
    assert!(!sc.get_add_open());
    assert!(sc.get_running());
    assert!(sc.get_batch_label().contains("Batch 2 of 2"));
    let err = h.app.borrow_mut().undo(&h.exam).unwrap_err().to_string();
    assert!(err.contains("being added"), "{err}");
    assert!(h.app.borrow().results(&h.exam).is_none());
    assert_eq!(
        h.app.borrow().dashboard().exams[0].status,
        shell_slint::backend::ExamStatus::Scanning
    );
    // the review screen says why its queue is empty (never "no open items"), and the item
    // open before the batch is gone: nothing of the closed exam is offered for a decision
    h.shell.navigate(Page::Review);
    let rv = ui.global::<ReviewVM>();
    assert!(rv.get_empty_text().contains("being graded"));
    assert!(!rv.get_has_item(), "{}", rv.get_caption());
    assert!(with_prefix(ui, "Accept").is_empty());
    assert!(shown(ui, "Nothing to review"));
    tab(ui, "Scan").invoke_accessible_default_action();
    run_held(&h, &held);

    // reopened with every booklet; the notices of the new pages are in the activity
    assert!(!sc.get_running());
    assert_eq!(sc.get_batch_label().to_string(), "Batch 2 of 2 · complete");
    let batch = h.app.borrow().batch_progress(&h.exam).expect("batch");
    let recon = |label: &str| {
        batch
            .reconciliation
            .iter()
            .find(|r| r.label == label)
            .map(|r| r.value.clone())
            .unwrap_or_else(|| panic!("no {label} line"))
    };
    assert_eq!(recon("Booklets"), "8");
    assert_eq!(recon("Blank backs dropped"), "1");
    assert_eq!(recon("Read turned upright"), "1");
    let activity = batch.activity.join("\n");
    assert!(activity.contains("5 → 8 booklets"), "{activity}");
    assert!(activity.contains("1 decision kept"), "{activity}");
    assert!(
        batch.activity.iter().any(|l| l.starts_with("REG-002 ")),
        "{activity}"
    );
    assert!(
        batch
            .activity
            .iter()
            .any(|l| l.starts_with("CAP-012 ") && l.contains("blank")),
        "{activity}"
    );
    // the pills count sheets: every booklet once
    assert_eq!(
        batch.sheets.auto + batch.sheets.review + batch.sheets.rejected,
        8
    );
    assert_eq!(
        h.app
            .borrow()
            .results(&h.exam)
            .expect("results")
            .stats
            .students,
        8
    );
    // the day-1 decision is still the reviewer's, and still in the history
    let kept = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            let b = p
                .session
                .booklets
                .iter()
                .find(|b| p.session.pages[b.pages[0]].page_id == first_page)
                .expect("the booklet");
            b.questions[q].status
        })
        .expect("project");
    assert_eq!(kept, ResponseStatus::Confirmed);
    assert!(h.app.borrow().review_history(&h.exam).len() >= before);
    // a decision taken before the batch was carried over: undo says so instead of rewriting it
    let err = h.app.borrow_mut().undo(&h.exam).unwrap_err().to_string();
    assert!(err.contains("can no longer be undone"), "{err}");
    // the review selection starts again on the reloaded queue
    h.shell.navigate(Page::Review);
    if let Some(id) = h.shell.current_item() {
        assert!(h.app.borrow().review_item(&h.exam, id).is_some());
    }
}

/// An answer decided on a light mark, and a darker scan of the same sheet added later that reads
/// otherwise: the review screen proposes the decision, says what the new run reads beside it, and
/// accepting it keeps the answer without another reason.
#[test]
fn req_a11_real_backend_a_decision_asked_again_is_shown_with_the_new_reading() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 5,
        folder: "asked-again-quiz",
        ..MIDTERM
    };
    let day1 = synth::write_scans(&spec, &dir.path().join("day1"));
    let project = dir.path().join("asked-again-quiz/project.omrproj");
    grade(&synth::definition(&spec), &day1, &project);
    // sheet 3 has a light fill and no version; the darker scan of it comes on day two
    let truth = synth::sheet_truth(&spec, 3);
    let q = truth.light.iter().position(|l| *l).expect("a light fill");
    let marked = truth.answers[q].expect("its option");
    let day2 = dir.path().join("day2");
    std::fs::create_dir_all(&day2).expect("folder");
    synth::write_darker_scan(&spec, 3, &day2.join("scan-again.jpg"));

    let (spawn, held) = held_spawner();
    let mut app = AppBackend::project(&project, "principal:a11").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    let of_sheet = |h: &Harness| {
        let queue = h.app.borrow().review_queue(&h.exam, Lane::Marks);
        queue
            .groups
            .iter()
            .flat_map(|g| g.items.iter().map(move |i| (g, i)))
            .find(|(_, i)| {
                let (bk, item_q) = h.subject(i.id);
                item_q == q
                    && h.app
                        .borrow()
                        .with_project(&h.exam, |p| {
                            p.session.booklets[bk].identity.student.as_deref()
                                == Some(truth.roster_id.as_str())
                        })
                        .expect("project")
            })
            .map(|(g, i)| (g.title.clone(), i.clone()))
            .expect("the question of the light fill")
    };
    // the reviewer decides against the light mark
    let (_, first) = of_sheet(&h);
    h.shell.select_item(Some(first.id));
    let kept = letter((marked + 1) % synth::OPTIONS);
    let reason = h.choose_and_accept(
        &kept,
        &kept,
        Decision::Option((marked + 1) % synth::OPTIONS),
    );
    assert!(reason.is_some(), "an override gives a reason");
    // and gives the sheet the version its answers do not fit
    let of_version = |h: &Harness| {
        let queue = h.app.borrow().review_queue(&h.exam, Lane::Scoring);
        let version = queue.groups.iter().find(|g| g.code == "SCO-005");
        version.expect("the question of the version").items[0].id
    };
    let version = of_version(&h);
    h.shell.select_item(Some(version));
    let other = 1 - truth.form as u8;
    let given = letter(other);
    let reason = h.choose_and_accept(&given, &given, Decision::Option(other));
    assert!(reason.is_some(), "an override gives a reason");
    // answered, its record says what Mizan proposed
    let summary = h.item(version).summary;
    let fits = format!("Suggestion version {}, inferred", letter(1 - other));
    assert!(summary.contains(&fits), "{summary}");

    h.app
        .borrow_mut()
        .add_scans(&h.exam, &[day2])
        .expect("day two");
    run_held(&h, &held);
    h.shell.navigate(Page::Review);
    let (group, again) = of_sheet(&h);
    assert_eq!(group, "A decision to confirm again");
    assert!(again.detail.ends_with(" · decided before"), "{again:?}");
    h.shell.select_item(Some(again.id));
    settle();
    let rv = ui.global::<ReviewVM>();
    let read = letter(marked);
    assert_eq!(rv.get_suggestion_word(), kept.as_str());
    assert_eq!(rv.get_suggestion_source(), "Decided before");
    assert_eq!(rv.get_suggestion_detail(), format!("This run reads {read}"));
    assert_eq!(rv.get_suggestion_tag(), "SYS-032 · decided before");
    let summary = rv.get_summary();
    assert!(
        summary.ends_with(&format!(
            "A reviewer decided {kept}; this run reads {read}."
        )),
        "{summary}"
    );
    one(ui, &format!("Accept {kept}")).invoke_accessible_default_action();
    let (bk, _) = h.subject(again.id);
    let (answer, status, _) = h.booklet(bk, q);
    assert_eq!(
        (answer, status),
        (
            Response::Single((marked + 1) % synth::OPTIONS),
            ResponseStatus::Changed
        )
    );

    let version = of_version(&h);
    h.shell.select_item(Some(version));
    settle();
    assert_eq!(rv.get_suggestion_word(), given.as_str());
    assert_eq!(rv.get_suggestion_source(), "Decided before");
    let detail = rv.get_suggestion_detail();
    assert!(detail.starts_with("Likelihood margin -"), "{detail}");
    let summary = rv.get_summary();
    let kept = format!("A reviewer decided version {given}.");
    assert!(summary.ends_with(&kept), "{summary}");
}

/// The Batch reconciliation line `label` as the Scan screen shows it.
fn recon_line(ui: &AppWindow, label: &str) -> String {
    let recon = ui.global::<ScanVM>().get_recon();
    let line = recon.iter().find(|kv| kv.label == label);
    line.map(|kv| kv.value.to_string())
        .unwrap_or_else(|| panic!("no {label:?} line"))
}

/// The Scan screen of a six-sheet quiz graded in two batches, the second with a page scanned
/// turned and a blank back.
fn two_batch_quiz(dir: &Path) -> Harness {
    let spec = synth::Spec {
        sheets: 6,
        folder: "two-batch-quiz",
        ..synth::BARE
    };
    let built = synth::build_in_two_batches(&spec, dir, 3);
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    tab(&h.ui, "Scan").invoke_accessible_default_action();
    h
}

/// The PAGES tile of a finished batch shows the pages read, as the Batch reconciliation counts
/// them, and its caption the pages found, blank and refused, each figure joined to its word by
/// a no-break space: a blank back is no page read. A screen reader hears the whole caption,
/// and the pipeline's progress names the pages read.
#[test]
fn req_a11_real_scan_pages_tile_counts_the_pages_read() {
    let dir = tempfile::tempdir().expect("temp dir");
    let h = two_batch_quiz(dir.path());
    let ui = &h.ui;
    assert_eq!(recon_line(ui, "Pages read"), "6 of 7");
    assert_eq!(recon_line(ui, "Blank backs dropped"), "1");
    let sc = ui.global::<ScanVM>();
    assert_eq!(sc.get_pages_value(), "6");
    assert_eq!(
        sc.get_pages_caption(),
        "of 7\u{a0}found · 1\u{a0}blank, 0\u{a0}refused"
    );
    // read out whole, however narrow the tile: the tile, and the pipeline's progress
    one(
        ui,
        "PAGES: 6, of 7\u{a0}found · 1\u{a0}blank, 0\u{a0}refused",
    );
    assert_eq!(
        one(ui, "Pages recognised").accessible_value().as_deref(),
        Some("6 of 7\u{a0}found · 1\u{a0}blank, 0\u{a0}refused")
    );
}

/// The Scan log of a finished batch says the whole run's time right under its header, before
/// the pages' notices (here a page read turned and a blank back), however many they are.
#[test]
fn req_a11_real_scan_log_keeps_the_total_under_its_header() {
    let dir = tempfile::tempdir().expect("temp dir");
    let h = two_batch_quiz(dir.path());
    let log: Vec<String> =
        h.ui.global::<ScanVM>()
            .get_activity()
            .iter()
            .map(|l| l.to_string())
            .collect();
    assert!(log[0].ends_with(" workers"), "{log:?}");
    assert!(
        log[1].starts_with("graded in ")
            && log[1].ends_with(" ms (files read to results saved; exports left out)"),
        "{log:?}"
    );
    for code in ["REG-002 ", "CAP-012 "] {
        let at = log.iter().position(|l| l.starts_with(code));
        assert!(at.is_some_and(|at| at > 1), "{code}: {log:?}");
    }
}

/// The Batch reconciliation counts the answers Mizan sent to the reviewer: every question it
/// did not accept on its own, whichever lane holds it; a decision sends none back.
#[test]
fn req_a11_real_scan_counts_the_answers_sent_for_review() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        folder: "answers-quiz",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    let (sent, questions) = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            let all: Vec<_> = p
                .session
                .booklets
                .iter()
                .flat_map(|b| &b.questions)
                .collect();
            let sent = all
                .iter()
                .filter(|q| q.status != ResponseStatus::Auto)
                .count();
            (sent, all.len())
        })
        .expect("project");
    assert!(sent > 0 && sent < questions, "{sent} of {questions}");
    let line = format!("{sent} of {questions}");
    tab(ui, "Scan").invoke_accessible_default_action();
    assert_eq!(recon_line(ui, "Answers sent to you"), line);
    h.shell.navigate(Page::Review);
    one(ui, &accept_suggestion(ui)).invoke_accessible_default_action();
    assert_eq!(h.app.borrow().review_history(&h.exam).len(), 1);
    tab(ui, "Scan").invoke_accessible_default_action();
    assert_eq!(recon_line(ui, "Answers sent to you"), line);
}

/// The Batch reconciliation of a graded exam groups its figures by thousands, as the tiles over
/// it do: 34 sheets of 30 questions send some of their 1,020 answers to the reviewer.
#[test]
fn req_a11_real_scan_groups_the_answers_it_counts_by_thousands() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 34,
        folder: "thousands-quiz",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    tab(ui, "Scan").invoke_accessible_default_action();
    let line = recon_line(ui, "Answers sent to you");
    assert!(line.ends_with(" of 1,020"), "{line}");
}

/// Settles every open item through the backend: the suggestion where there is one, else the
/// first option, acknowledge or "not on roster"; an override gives the item's first reason.
fn resolve_everything(h: &Harness) {
    for _ in 0..1000 {
        let next = Lane::ALL.iter().find_map(|&l| {
            h.app
                .borrow()
                .review_queue(&h.exam, l)
                .groups
                .iter()
                .flat_map(|g| &g.items)
                .map(|i| i.id)
                .next()
        });
        let Some(id) = next else { return };
        let it = h.item(id);
        let sugg = it.suggestion.as_ref().map(|s| s.decision);
        let d = match (it.kind, sugg) {
            (ReviewKind::Notice, _) => Decision::Acknowledge,
            (_, Some(d)) => d,
            (ReviewKind::Identity, None) => Decision::NotOnRoster,
            _ => Decision::Option(0),
        };
        let reason = if h.app.borrow().needs_reason(&h.exam, id, d) {
            it.reasons.first().cloned()
        } else {
            None
        };
        h.app
            .borrow_mut()
            .apply_with_reason(
                &h.exam,
                id,
                ReviewAction::Resolve {
                    decision: d,
                    accepted_suggestion: sugg == Some(d),
                    note: String::new(),
                },
                reason,
            )
            .unwrap_or_else(|e| panic!("{} {id}: {e}", it.code));
    }
    panic!("the queue never emptied");
}

const PAGES: [Page; 7] = [
    Page::Exams,
    Page::Setup,
    Page::Scan,
    Page::Review,
    Page::Results,
    Page::Outcomes,
    Page::Settings,
];

/// Enter, the arrows, Space, letters, a digit and Escape, wherever the focus is.
fn press_keys(ui: &AppWindow) {
    for k in ["\n", "\u{f700}", "\u{f701}", " ", "a", "1", "n", "\u{1b}"] {
        key(ui, k);
    }
}

/// An empty workspace: every screen and key shows an empty state, nothing panics.
#[test]
fn req_a11_real_backend_empty_workspace_never_panics() {
    let empty = tempfile::tempdir().expect("temp dir");
    let app = AppBackend::workspace(empty.path(), "principal:a11");
    assert!(app.default_exam().is_none());
    let h = harness_for(app, ExamId("none".into()));
    for p in PAGES {
        h.shell.navigate(p);
        press_keys(&h.ui);
    }
    assert!(h.app.borrow().dashboard().exams.is_empty());
    assert!(!h.ui.global::<ScanVM>().get_available());
    assert!(!h.ui.global::<ResultsVM>().get_available());
    assert!(h.shell.current_item().is_none());
}

/// What only the demo shows (its exams' courses, its user, engine and workspace) and what the
/// screens showed before a binding filled them: never on screen in a real session.
fn demo_strings() -> Vec<String> {
    let d = shell_slint::demo::DemoBackend::new().dashboard();
    let mut v = vec![d.user.name, d.user.role, d.engine, d.workspace];
    for e in d.exams {
        v.extend([e.course_code, e.course_title, e.course_title_ar, e.batch_id]);
    }
    // its own values only, not a "—" it shows for a value it lacks
    v.retain(|s| s.chars().filter(|c| c.is_alphanumeric()).count() >= 3);
    v.extend(
        [
            "CS 211 Data Structures",
            "Midterm 1",
            "1448 H, 1st term",
            "Fall 2026",
            "Floor 40",
            "Project saved",
            "§",
            "WCAG",
        ]
        .map(String::from),
    );
    v
}

/// Fails, naming the screen and the text, when anything on screen shows one of `banned`, or a
/// "Saved" that no save made.
fn assert_none_shown(ui: &AppWindow, banned: &[String], screen: &str) {
    for t in all_texts(ui) {
        assert_ne!(t, "Saved", "{screen}: a \"Saved\" pill");
        if let Some(b) = banned.iter().find(|b| t.contains(b.as_str())) {
            panic!("{screen} shows {b:?} in {t:?}");
        }
    }
}

/// True when some text on screen contains `part`.
fn shown(ui: &AppWindow, part: &str) -> bool {
    all_texts(ui).iter().any(|t| t.contains(part))
}

/// G-2: a real session with no exam (an empty exams folder) shows nothing of the demo and no
/// placeholder: no course in the breadcrumbs, no capture-agent buttons, no "Saved", no step
/// done. The exams table says the folder is empty and leads to New exam and the Remark import;
/// every screen of one exam says none is open and leads back to Exams.
#[test]
fn req_a11_real_backend_empty_workspace_shows_no_demo_data() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::workspace(dir.path(), "principal:a11");
    app.set_spawner(spawn);
    let h = harness_for(app, ExamId("none".into()));
    let ui = &h.ui;
    let demo = demo_strings();
    for p in PAGES {
        h.shell.navigate(p);
        let screen = format!("{p:?} with no exam");
        assert_none_shown(ui, &demo, &screen);
        let a = ui.global::<App>();
        assert!(!a.get_has_exam(), "{screen}");
        assert_eq!(a.get_course(), "", "{screen}");
        assert_eq!(a.get_assessment(), "", "{screen}");
        if !matches!(p, Page::Exams | Page::Settings) {
            one(ui, "No exam open");
            one(ui, "Go to Exams");
        }
    }

    // Exams: an empty folder, and what to do about it
    h.shell.navigate(Page::Exams);
    one(ui, "No exams in this folder yet");
    assert!(
        by_label(ui, "Operator").is_empty(),
        "no role is made up for the user"
    );
    click(ui, &one(ui, "New exam…"));
    let ex = ui.global::<ExamsVM>();
    assert!(ex.get_new_open(), "New exam… opens the form");
    assert!(
        by_label(ui, "No exams in this folder yet").is_empty(),
        "the form covers the empty state (its buttons are never shown twice)"
    );
    click(ui, &one(ui, "Cancel"));
    assert!(!ex.get_new_open());
    click(ui, &one(ui, "Import from Remark export…"));
    assert!(
        ex.get_new_open(),
        "the Remark import opens on the New-exam form"
    );
    assert!(ui.global::<RemarkVM>().get_new_panel());
    one(ui, "Remark workbooks");
    ex.set_new_open(false);

    // Setup: no step is done or wanting, no key tag, no key buttons; Go to Exams goes there
    h.shell.navigate(Page::Setup);
    for (i, step) in [
        "Template",
        "Versions and key",
        "CLO mapping",
        "Roster",
        "Policies",
    ]
    .iter()
    .enumerate()
    {
        one(ui, &format!("{} {step}, to do", i + 1));
    }
    assert!(!shown(ui, "Key v"), "no key tag");
    assert!(by_label(ui, "Replace key…").is_empty());
    assert!(!ui.global::<SetupVM>().get_has_roster());
    click(ui, &one(ui, "Go to Exams"));
    assert_eq!(ui.global::<App>().get_page(), Page::Exams);

    // Scan: no capture agent to pause or stop, nothing to add scans to, no review to open
    h.shell.navigate(Page::Scan);
    for control in ["Pause", "Resume", "Stop", "Add scans…", "Open review"] {
        assert!(
            with_prefix(ui, control).is_empty(),
            "Scan with no exam offers {control:?}"
        );
    }
    assert!(!shown(ui, "workers"), "no engine line without a batch");

    // Review: no lanes, progress, undo or help for a code that is not there
    h.shell.navigate(Page::Review);
    assert!(by_label(ui, "Review progress").is_empty());
    assert!(by_label(ui, &undo_label()).is_empty());
    assert!(with_prefix(ui, "Help for").is_empty());
    assert!(!shown(ui, "audit head"));
    assert!(!shown(ui, "Two-person rule"));
}

/// An empty exams folder says what goes there in one sentence, 134 or 169 characters long
/// (without or with Open another folder…), and a line the page's width, 979 px at 1440 × 900, is
/// hard to follow back to the next. The sentence wraps within 560 px, centred under the title,
/// with room for each of its lines.
#[test]
fn req_a11_real_backend_empty_workspace_wraps_its_sentence_at_a_reading_width() {
    let dir = tempfile::tempdir().expect("temp dir");
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::workspace(dir.path(), "principal:a11");
    app.set_spawner(spawn);
    let h = harness_for(app, ExamId("none".into()));
    let ui = &h.ui;
    h.shell.navigate(Page::Exams);
    for (width, height) in [(1440.0, 900.0), (1280.0, 800.0)] {
        ui.window().set_size(slint::LogicalSize::new(width, height));
        settle();
        // the sentence has two forms (with Open another folder… and without): one is shown
        let m = with_prefix(ui, "Each exam graded into this folder is listed here.");
        assert_eq!(
            m.len(),
            1,
            "at {width} × {height}: {:?}",
            m.iter().map(|(l, _)| l).collect::<Vec<_>>()
        );
        let t = &m[0].1;
        let (p, s) = (t.absolute_position(), t.size());
        assert!(
            s.width <= 560.5,
            "at {width} × {height} the sentence is {} px wide",
            s.width
        );
        let title = one(ui, "No exams in this folder yet");
        let (tp, ts) = (title.absolute_position(), title.size());
        let off = (p.x + s.width / 2.0) - (tp.x + ts.width / 2.0);
        assert!(
            off.abs() <= 1.0,
            "at {width} × {height} the sentence's centre is {off} px from the title's"
        );
        // on two lines at least, each with its room
        assert!(
            s.height > 28.0,
            "at {width} × {height} the sentence is {} px high",
            s.height
        );
    }
}

/// Settings names the exams folder whole, as it names the folder of Mizan's own data: a long
/// path was cut to its last folders there, as the status bar cuts it, which left the instructor
/// guessing which folder it was.
#[test]
fn req_a11_real_settings_names_the_exams_folder_whole() {
    let dir = tempfile::tempdir().expect("temp dir");
    let ws = dir
        .path()
        .join("a folder with a long name")
        .join("and another long folder")
        .join("OMR Exams");
    std::fs::create_dir_all(&ws).expect("exams folder");
    let (spawn, _held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let h = harness_for(app, ExamId("none".into()));
    h.shell.navigate(Page::Settings);
    settle();
    let whole = shell_slint::bind::home_path(&ws);
    assert!(
        all_texts(&h.ui)
            .iter()
            .any(|t| shell_slint::bidi::plain(t) == whole),
        "Settings names the exams folder as {whole:?}"
    );
}

/// G-2: nothing of one exam stays on screen when another, or none, is shown: a graded exam's
/// course, key tag, release block and review crop are gone once the shell shows no exam, and
/// once it shows an exam that is being graded (whose screens say so). A fresh exam, graded from
/// the New-exam form, shows its own data and nothing of the demo.
#[test]
fn req_a11_real_backend_never_shows_a_previous_exam_or_the_demo() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let ws = dir.path().join("exams");
    let mut def = synth::definition(&spec);
    def.term = "Spring 2027".into();
    grade(&def, &scans, &ws.join("bare-quiz/project.omrproj"));
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    let demo = demo_strings();

    // the graded exam on every screen: what of it would be stale elsewhere
    for p in PAGES {
        h.shell.navigate(p);
        assert_none_shown(ui, &demo, &format!("{p:?} of a graded exam"));
    }
    h.shell.navigate(Page::Review);
    let caption = ui.global::<ReviewVM>().get_caption().to_string();
    assert!(caption.contains("booklet"), "{caption}");
    let key_status = ui.global::<SetupVM>().get_key_status().to_string();
    assert!(!key_status.is_empty());
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    assert!(rs.get_release_blocked(), "an inferred key blocks release");
    let reason = rs.get_release_reason().to_string();
    let mut stale = vec![
        spec.course_code.to_string(),
        spec.course_title.to_string(),
        caption,
        key_status,
        reason,
    ];
    stale.extend(demo.iter().cloned());

    // the exam is gone (its folder removed, say): no screen keeps any of it
    h.shell.select_exam(&ExamId("gone".into()));
    for p in PAGES {
        h.shell.navigate(p);
        let screen = format!("{p:?} after the exam is gone");
        assert_eq!(ui.global::<App>().get_course(), "", "{screen}");
        assert!(!ui.global::<App>().get_has_exam(), "{screen}");
        if p != Page::Exams {
            assert_none_shown(ui, &stale, &screen);
        }
    }
    assert!(!ui.global::<SetupVM>().get_has_roster());
    assert_eq!(ui.global::<SetupVM>().get_key_status(), "");
    assert!(!ui.global::<ResultsVM>().get_release_blocked());
    assert!(!ui.global::<ReviewVM>().get_has_item());

    // a new exam from the New-exam card, held while it is graded
    h.shell.navigate(Page::Exams);
    click(ui, &one(ui, "New exam"));
    one(ui, "Scan files or folders").set_accessible_value(scans.to_str().unwrap());
    one(ui, "Exam title").set_accessible_value("Quiz 9");
    one(ui, "Course code").set_accessible_value("MATH 299");
    one(ui, "Number of questions").set_accessible_value("30");
    settle_card(&h, &held);
    click(ui, &one(ui, PROVISIONAL));
    click(ui, &one(ui, "Grade exam"));
    assert!(h.app.borrow().grading_in_progress());
    for p in PAGES {
        h.shell.navigate(p);
        let screen = format!("{p:?} of an exam being graded");
        assert!(ui.global::<App>().get_has_exam(), "{screen}");
        assert!(
            ui.global::<App>().get_course().contains("MATH 299"),
            "{screen}"
        );
        if p != Page::Exams {
            assert_none_shown(ui, &stale, &screen);
        }
    }
    // the screens with nothing yet say why
    h.shell.navigate(Page::Setup);
    assert!(shown(ui, "being graded"), "Setup says why it is empty");
    h.shell.navigate(Page::Results);
    assert!(shown(ui, "being graded"), "Results says why it is empty");
    h.shell.navigate(Page::Outcomes);
    assert!(shown(ui, "being graded"), "Outcomes says why it is empty");
    assert!(!ui.global::<OutcomesVM>().get_empty_to_setup());
    h.shell.navigate(Page::Review);
    one(ui, "No review queue");
    one(ui, "Nothing to review");
    assert!(shown(ui, "being graded"), "the review canvas says why");

    // graded: its own data, nothing of the demo; no CLOs, and Outcomes says where to load them
    run_held(&h, &held);
    for p in PAGES {
        h.shell.navigate(p);
        assert_none_shown(ui, &demo, &format!("{p:?} of the fresh exam"));
    }
    h.shell.navigate(Page::Outcomes);
    one(ui, "No CLOs for this exam");
    click(ui, &one(ui, "Load a CLO file in Setup"));
    assert_eq!(ui.global::<App>().get_page(), Page::Setup);
}

/// Every screen and the keyboard on a project that breaks naive code: no roster, no CLOs, an
/// inferred key, and then no review item left. Nothing panics, every screen shows an honest
/// state, and data the project lacks is never shown as real.
#[test]
fn req_a11_real_backend_edge_projects_never_panic() {
    let pages = PAGES;
    let keys = press_keys;
    // no roster, no CLOs, an inferred key
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("bare-quiz/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
    let ui = &h.ui;
    for p in pages {
        h.shell.navigate(p);
        keys(ui);
    }
    assert!(
        h.app.borrow().outcomes(&h.exam).is_none(),
        "no CLOs, no outcomes"
    );
    let r = h.app.borrow().results(&h.exam).expect("results");
    assert_eq!(r.stats.roster, 0, "no roster is never shown as one");
    assert!(
        r.key_label.to_uppercase().contains("INFERRED"),
        "{}",
        r.key_label
    );
    assert!(
        r.blackboard_blocked
            .as_deref()
            .is_some_and(|m| m.contains("inferred"))
    );
    h.shell.navigate(Page::Results);
    let rs = ui.global::<ResultsVM>();
    assert!(rs.get_students_caption().contains("no roster"));
    one(ui, "Export…").invoke_accessible_default_action();
    assert!(!rs.get_blackboard_ready());
    assert_eq!(
        one(ui, "Write Blackboard CSV").accessible_enabled(),
        Some(false)
    );
    let setup = h.app.borrow().exam_setup(&h.exam).expect("setup");
    assert!(setup.clos.is_empty());
    assert_eq!(
        h.app.borrow().dashboard().exams[0].roster_count,
        0,
        "no roster students are invented"
    );

    // an override reason that needs a note: typed, then Accept clicked with the mouse
    h.shell.navigate(Page::Review);
    let marks = Lane::ALL.iter().find_map(|&l| {
        let q = h.app.borrow().review_queue(&h.exam, l);
        q.groups
            .iter()
            .flat_map(|g| &g.items)
            .find(|i| i.kind == ReviewKind::Mark)
            .map(|i| (l, i.id))
    });
    assert!(marks.is_some(), "the bare quiz has a mark item to override");
    if let Some((lane, id)) = marks {
        h.shell.set_lane(lane);
        h.shell.select_item(Some(id));
        let it = h.item(id);
        let sugg = it.suggestion.as_ref().map(|s| s.decision);
        let o = (0..it.bubbles.len() as u8)
            .map(Decision::Option)
            .find(|d| Some(*d) != sugg && h.app.borrow().needs_reason(&h.exam, id, *d))
            .expect("an option that overrides the engine");
        h.shell.choose(o);
        // the family's first codes and Other, and every canonical code one chip away (§14.4)
        assert!(it.reasons.len() > 5, "{:?}", it.reasons);
        assert_eq!(with_prefix(ui, "Reason: ").len(), 5);
        one(ui, &format!("{} more reasons…", it.reasons.len() - 5))
            .invoke_accessible_default_action();
        for code in &it.reasons {
            one(ui, &format!("Reason: {}", words(code)));
        }
        one(ui, "Fewer reasons");
        one(ui, "Reason: Other").invoke_accessible_default_action();
        let wait = one(ui, "Write why in the note");
        assert_eq!(wait.accessible_enabled(), Some(false));
        // the note is in the view-model as soon as it is entered (two-way), so the commit that
        // follows reads it whichever way Accept is pressed
        one(ui, "Reviewer note (personal data, PDPL)")
            .set_accessible_value("intent clear from the margin");
        let accept = format!(
            "Accept {}",
            it.bubbles[usize::from(match o {
                Decision::Option(i) => i,
                _ => 0,
            })]
            .label
        );
        one(ui, &accept).invoke_accessible_default_action();
        let last = h
            .app
            .borrow()
            .review_history(&h.exam)
            .pop()
            .expect("recorded");
        assert_eq!(last.reason.as_deref(), Some("OTHER"));
        assert!(matches!(
            last.action,
            ReviewAction::Resolve { ref note, .. } if note == "intent clear from the margin"
        ));
    }

    // an identity without a roster: the student number as written on the sheet, typed
    let ident = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Identity)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .map(|i| i.id)
        .next();
    assert!(
        ident.is_some(),
        "the bare quiz has an identity item to type a number for"
    );
    if let Some(id) = ident {
        h.shell.set_lane(Lane::Identity);
        h.shell.select_item(Some(id));
        assert!(h.item(id).identity.expect("evidence").candidates.is_empty());
        one(ui, "Student number").set_accessible_value("926 004-1262");
        one(ui, "Use number").invoke_accessible_default_action();
        if let Some((_, first)) = with_prefix(ui, "Reason: ").into_iter().next() {
            // the typed number overrides the engine's reading: a reason first
            first.invoke_accessible_default_action();
        }
        one(ui, "Accept student 9260041262").invoke_accessible_default_action();
        let student = h
            .app
            .borrow()
            .with_project(&h.exam, |p| {
                let it = p.session.review.item(id.0).expect("item");
                let b = &p.session.booklets[it.booklet.expect("booklet")];
                (
                    b.identity.student.clone(),
                    b.identity.confirmed,
                    it.is_open(),
                )
            })
            .expect("project");
        assert_eq!(student, (Some("9260041262".into()), true, false));
    }

    // the same project once no review item is left
    resolve_everything(&h);
    assert_eq!(h.open_items(), 0);
    for p in pages {
        h.shell.navigate(p);
        keys(ui);
    }
    h.shell.navigate(Page::Review);
    assert!(h.shell.current_item().is_none());
    assert!(!ui.global::<ReviewVM>().get_has_item());
    one(ui, &undo_label()).invoke_accessible_default_action();
    assert!(
        h.shell.current_item().is_some(),
        "undo re-opens the last item"
    );
}

#[test]
fn req_a11_real_backend_an_override_reason_is_chosen_from_the_keyboard() {
    // The reason chips took no keyboard: an answer typed against the engine's reading waited on
    // "Choose a reason" until the mouse chose one. Shift+Tab from the note reaches them, and
    // Space chooses, as on every other control of the pane.
    use slint::platform::Key;
    use support::a11::{chord, hold, settle, special};
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        folder: "reason-keys",
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("reason-keys/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    let rv = ui.global::<ReviewVM>();
    h.shell.navigate(Page::Review);
    let (lane, id) = Lane::ALL
        .iter()
        .find_map(|&l| {
            let q = h.app.borrow().review_queue(&h.exam, l);
            q.groups
                .iter()
                .flat_map(|g| &g.items)
                .find(|i| i.kind == ReviewKind::Mark)
                .map(|i| (l, i.id))
        })
        .expect("a mark item");
    h.shell.set_lane(lane);
    h.shell.select_item(Some(id));
    let it = h.item(id);
    let sugg = it.suggestion.as_ref().map(|s| s.decision);
    let o = (0..it.bubbles.len() as u8)
        .find(|&o| {
            Some(Decision::Option(o)) != sugg
                && h.app
                    .borrow()
                    .needs_reason(&h.exam, id, Decision::Option(o))
        })
        .expect("an option that overrides the engine");
    // Shift+Tab from the note passes the rescan, escalate and defer buttons, and the group
    // button when it can be pressed (Accept waits for a reason and takes no keyboard): the last
    // reason chip comes next
    let to_last_reason = || {
        click(ui, &one(ui, "Reviewer note (personal data, PDPL)"));
        settle();
        let buttons = 2 + usize::from(rv.get_has_scan()) + usize::from(rv.get_group_enabled());
        for _ in 0..=buttons {
            chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
        }
    };
    // the answer's key: the commit waits for a reason
    one(ui, &accept_suggestion(ui));
    key(ui, &letter(o));
    assert_eq!(h.shell.pending(), Some(Decision::Option(o)));
    assert_eq!(one(ui, "Choose a reason").accessible_enabled(), Some(false));
    let first: Vec<String> = with_prefix(ui, "Reason: ")
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    let more = format!("{} more reasons…", it.reasons.len() - first.len());
    // the last chip lists every reason: held, Space does so once and chooses none of them
    to_last_reason();
    hold(ui, " ", 2);
    one(ui, "Fewer reasons");
    let all = with_prefix(ui, "Reason: ");
    assert_eq!(all.len(), it.reasons.len());
    assert!(
        all.iter()
            .all(|(_, r)| r.accessible_checked() == Some(false))
    );
    // a key the chip does not take is the canvas's: the answer is taken back, the chips go,
    // and the next key reaches the canvas still
    key(ui, &letter(o));
    assert_eq!(h.shell.pending(), None);
    key(ui, &letter(o));
    assert_eq!(h.shell.pending(), Some(Decision::Option(o)));
    // "Fewer reasons" goes with the reasons it hid: the canvas takes the keys (F1 opens the
    // code help)
    to_last_reason();
    key(ui, " ");
    one(ui, &more);
    special(ui, Key::F1);
    assert!(rv.get_help_open(), "F1 after the list was shortened");
    special(ui, Key::F1);
    // listed again, the keyboard stays where the switch was: Space chooses the reason now
    // there, one the first chips did not show, and hands the keys to the canvas
    to_last_reason();
    key(ui, " ");
    key(ui, " ");
    let chosen: Vec<String> = with_prefix(ui, "Reason: ")
        .into_iter()
        .filter(|(_, r)| r.accessible_checked() == Some(true))
        .map(|(l, _)| l)
        .collect();
    assert_eq!(chosen.len(), 1, "{chosen:?}");
    assert!(!first.contains(&chosen[0]), "{} was shown first", chosen[0]);
    let accept = format!("Accept {}", it.bubbles[usize::from(o)].label);
    assert_eq!(one(ui, &accept).accessible_enabled(), Some(true));
    special(ui, Key::Return);
    let last = h
        .app
        .borrow()
        .review_history(&h.exam)
        .pop()
        .expect("recorded");
    assert!(matches!(
        last.action,
        ReviewAction::Resolve { decision: Decision::Option(d), .. } if d == o
    ));
    assert_eq!(
        last.reason.map(|r| format!("Reason: {}", words(&r))),
        Some(chosen[0].clone())
    );
}

#[test]
fn req_a11_real_backend_the_reason_warning_goes_once_a_reason_is_chosen() {
    // "This overrides the suggestion: choose a reason first" stayed on the status line
    // once the reason was chosen, beside an Accept that no longer waited for one.
    use slint::platform::Key;
    use support::a11::special;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        folder: "reason-warning",
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("reason-warning/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
    let ui = &h.ui;
    let app = ui.global::<App>();
    h.shell.navigate(Page::Review);
    let (id, d) = an_override(&h, Lane::Marks, ReviewKind::Mark);
    let Decision::Option(o) = d else {
        panic!("a mark item's answer: {d:?}")
    };
    h.shell.set_lane(Lane::Marks);
    h.shell.select_item(Some(id));
    key(ui, &letter(o));
    assert_eq!(h.shell.pending(), Some(d));
    // Enter before a reason is chosen: the status line asks for one
    special(ui, Key::Return);
    assert_eq!(
        app.get_message(),
        "This overrides the suggestion: choose a reason first"
    );
    let it = h.item(id);
    let code = it.reasons.first().expect("reason codes");
    one(ui, &format!("Reason: {}", words(code))).invoke_accessible_default_action();
    assert_eq!(app.get_message(), "", "a reason is chosen");
    // what the status line says next stays: the decision recorded
    let accept = format!("Accept {}", it.bubbles[usize::from(o)].label);
    one(ui, &accept).invoke_accessible_default_action();
    assert!(
        app.get_message().starts_with("Recorded "),
        "{}",
        app.get_message()
    );
}

/// The window of `app` drawn by the software renderer at `width` × `height`, as the user sees
/// it: real fonts, where the testing backend's fixed text metrics would make the screens
/// shorter. Slint keeps one platform per thread, so a test makes one such window; drawing it
/// ([`screenshot::capture`]) lets it settle.
fn drawn(
    app: AppBackend,
    width: u32,
    height: u32,
) -> (
    Harness,
    std::rc::Rc<slint::platform::software_renderer::MinimalSoftwareWindow>,
) {
    use shell_slint::screenshot;
    use std::cell::RefCell;
    use std::rc::Rc;
    let window = screenshot::install_platform().expect("headless platform");
    window.set_size(slint::PhysicalSize::new(width, height));
    let exam = app.default_exam().expect("an exam");
    let ui = AppWindow::new().expect("window");
    ui.global::<shell_slint::ui::Theme>()
        .set_reduce_motion(true);
    let app = Rc::new(RefCell::new(app));
    let dynamic: Rc<RefCell<dyn Backend>> = app.clone();
    let shell = shell_slint::bind::Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    let h = Harness {
        ui,
        app,
        shell,
        exam,
    };
    (h, window)
}

/// An open item of `kind` in `lane` and a decision on it that overrides the engine: the pane
/// asks for a reason.
fn an_override(h: &Harness, lane: Lane, kind: ReviewKind) -> (ItemId, Decision) {
    let q = h.app.borrow().review_queue(&h.exam, lane);
    q.groups
        .iter()
        .flat_map(|g| &g.items)
        .filter(|i| i.kind == kind)
        .find_map(|i| {
            let it = h.item(i.id);
            let listed = it
                .identity
                .as_ref()
                .map_or(0, |e| e.candidates.len().min(3)) as u8;
            let choices: Vec<Decision> = if kind == ReviewKind::Identity {
                (0..listed)
                    .map(Decision::Candidate)
                    .chain([Decision::NotOnRoster])
                    .collect()
            } else {
                (0..it.bubbles.len() as u8).map(Decision::Option).collect()
            };
            choices
                .into_iter()
                .find(|&d| h.app.borrow().needs_reason(&h.exam, i.id, d))
                .map(|d| (i.id, d))
        })
        .expect("an item with a decision that overrides the engine")
}

/// What of the screen on show lies outside its body, between the top bar's bottom and the status
/// bar's top: every element with an accessible role that reaches past either, as "label (role)
/// from y to y", and every scrolling list that does. The bars and the navigation rail are left
/// out, and so is what a scrolling list holds: the list clips what it scrolls away.
fn outside_the_body(ui: &AppWindow) -> Vec<String> {
    use i_slint_backend_testing::{AccessibleRole, ElementHandle, ElementQuery};
    use std::collections::BTreeSet;
    // an element is reported once per level of its inheritance chain: told apart by place
    let place = |e: &ElementHandle| {
        let (p, s) = (e.absolute_position(), e.size());
        (
            e.accessible_label().unwrap_or_default().to_string(),
            format!("{:?}", e.accessible_role()),
            [p.x, p.y, s.width, s.height].map(|v| (v * 4.0) as i64),
        )
    };
    let edge = |kind: &str, bottom: bool| {
        ElementHandle::find_by_element_type_name(ui, kind)
            .map(|e| e.absolute_position().y + if bottom { e.size().height } else { 0.0 })
            .fold(f32::NAN, f32::max)
    };
    let (top, foot) = (edge("TopBar", true), edge("StatusBar", false));
    assert!(
        top.is_finite() && foot.is_finite(),
        "a top bar and a status bar"
    );
    let mut found = Vec::new();
    let mut held = BTreeSet::new();
    for kind in ["TopBar", "StatusBar", "NavRail", "ScrollView"] {
        for e in ElementHandle::find_by_element_type_name(ui, kind) {
            held.insert(place(&e));
            held.extend(e.query_descendants().find_all().iter().map(place));
            let (p, s) = (e.absolute_position(), e.size());
            if kind == "ScrollView" && (p.y < top - 0.5 || p.y + s.height > foot + 0.5) {
                found.push(format!(
                    "a scrolling list from {:.0} to {:.0}",
                    p.y,
                    p.y + s.height
                ));
            }
        }
    }
    for e in ElementQuery::from_root(ui).match_descendants().find_all() {
        if matches!(e.accessible_role(), None | Some(AccessibleRole::None))
            || e.computed_opacity() <= 0.0
        {
            continue;
        }
        let (p, s) = (e.absolute_position(), e.size());
        if s.width <= 0.0 || s.height <= 0.0 || held.contains(&place(&e)) {
            continue;
        }
        if p.y < top - 0.5 || p.y + s.height > foot + 0.5 {
            let item = format!(
                "{:?} ({:?}) from {:.0} to {:.0}",
                e.accessible_label().unwrap_or_default().as_str(),
                e.accessible_role().unwrap_or(AccessibleRole::None),
                p.y,
                p.y + s.height
            );
            if !found.contains(&item) {
                found.push(item);
            }
        }
    }
    found
}

#[test]
fn req_a11_real_backend_review_keeps_every_control_above_the_status_bar() {
    // Drawn with real fonts, the decision pane of an override ran past the status bar, at
    // 1280 × 800 already with the first reasons shown: the note and the buttons over it lay
    // under the bar and off the window, out of the pointer's reach. Nothing of Review may lie
    // outside the screen's body, every reason shown or not, for a mark and for an identity;
    // what a scrolling list holds is the list's to show.
    use shell_slint::screenshot;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "fit-review",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11").expect("open");
    let (h, window) = drawn(app, 1440, 900);
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    let rv = ui.global::<ReviewVM>();
    let mark = (Lane::Marks, an_override(&h, Lane::Marks, ReviewKind::Mark));
    let identity = (
        Lane::Identity,
        an_override(&h, Lane::Identity, ReviewKind::Identity),
    );
    let mut found = Vec::new();
    for (width, height) in [(1440, 900), (1280, 800)] {
        window.set_size(slint::PhysicalSize::new(width, height));
        for (lane, (id, d)) in [mark, identity] {
            for every in [false, true] {
                h.shell.set_lane(lane);
                h.shell.select_item(Some(id));
                // drawn before the decision, as the reviewer sees the item: the pane opens at its
                // top and shows its end, the reasons and the note in view, once a reason is asked
                screenshot::capture(&window);
                h.shell.choose(d);
                screenshot::capture(&window);
                assert!(rv.get_reason_needed(), "{lane:?}: {d:?} asks for a reason");
                if every {
                    // the last chip lists every reason
                    let reasons = rv.get_reasons();
                    let switch = reasons
                        .row_data(reasons.row_count() - 1)
                        .expect("the reasons' last chip")
                        .label;
                    one(ui, &switch).invoke_accessible_default_action();
                    screenshot::capture(&window);
                    one(ui, "Fewer reasons");
                }
                let what = if every {
                    "every reason"
                } else {
                    "the first reasons"
                };
                found.extend(
                    outside_the_body(ui)
                        .into_iter()
                        .map(|f| format!("{width}x{height}, {lane:?} with {what}: {f}")),
                );
            }
        }
    }
    assert!(
        found.is_empty(),
        "outside the screen's body:\n{}",
        found.join("\n")
    );
}

const NOTE: &str = "Reviewer note (personal data, PDPL)";

/// The decision pane's box: left, top, right and bottom.
fn decision_pane(ui: &AppWindow) -> [f32; 4] {
    use i_slint_backend_testing::ElementHandle;
    let e = ElementHandle::find_by_element_type_name(ui, "DecisionPane")
        .next()
        .expect("the decision pane");
    let (p, s) = (e.absolute_position(), e.size());
    [p.x, p.y, p.x + s.width, p.y + s.height]
}

/// The top of what the decision pane shows first: its topmost element with a label.
fn first_in_pane(ui: &AppWindow) -> f32 {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};
    let [left, top, right, _] = decision_pane(ui);
    ElementQuery::from_root(ui)
        .match_descendants()
        .find_all()
        .into_iter()
        .filter(|e| {
            let x = e.absolute_position().x;
            !matches!(e.accessible_role(), None | Some(AccessibleRole::None))
                && e.accessible_label().is_some_and(|l| !l.is_empty())
                && (left..right).contains(&x)
                && e.absolute_position().y + e.size().height > top
        })
        .map(|e| e.absolute_position().y)
        .fold(f32::MAX, f32::min)
}

/// Where `label` is in the window: its top and bottom.
fn span(ui: &AppWindow, label: &str) -> (f32, f32) {
    let e = one(ui, label);
    let (p, s) = (e.absolute_position(), e.size());
    (p.y, p.y + s.height)
}

#[test]
fn req_a11_real_backend_the_decision_pane_opens_at_its_top_and_ends_where_it_asks() {
    // The decision pane of an identity override is taller than the window: in an 800 px window
    // the note and the buttons over it lay under the status bar, and in a 900 px one the
    // keyboard legend under them. The pane scrolls: an item that asks for a reason shows the
    // pane's end, where Accept and the note are, and the next item opens at the pane's top,
    // where its suggestion is. In a 900 px window an identity's column is taller than the pane
    // before it asks for anything, so an identity opened after that end would show its own end
    // instead; another exam's item with the same number is another item too.
    use shell_slint::screenshot;
    let dir = tempfile::tempdir().expect("temp dir");
    // the exam graded into two folders: two exams, the same items in each
    for folder in ["pane-ends", "pane-ends-again"] {
        let spec = synth::Spec {
            sheets: 12,
            folder,
            ..MIDTERM
        };
        synth::build(&spec, dir.path());
    }
    let app = AppBackend::workspace(dir.path(), "principal:a11");
    let exams: Vec<ExamId> = app.dashboard().exams.into_iter().map(|e| e.id).collect();
    let (h, window) = drawn(app, 1280, 800);
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    let (id, d) = an_override(&h, Lane::Identity, ReviewKind::Identity);
    let other = exams
        .into_iter()
        .find(|e| *e != h.exam)
        .expect("a second exam");
    let twin = h.app.borrow().review_item(&other, id);
    assert!(
        twin.is_some_and(|t| t.kind == ReviewKind::Identity && t.serial == h.item(id).serial),
        "the second exam has the same identity item"
    );
    for (width, height) in [(1280, 800), (1440, 900)] {
        window.set_size(slint::PhysicalSize::new(width, height));
        h.shell.select_exam(&h.exam);
        h.shell.set_lane(Lane::Identity);
        h.shell.select_item(Some(id));
        screenshot::capture(&window);
        let [_, top, _, bottom] = decision_pane(ui);
        let first = first_in_pane(ui);
        assert!(
            first >= top,
            "{width}x{height}: the pane shows its first line at {first}"
        );
        h.shell.choose(d);
        screenshot::capture(&window);
        one(ui, "Choose a reason");
        let (note_top, note_bottom) = span(ui, NOTE);
        assert!(
            note_top >= top && note_bottom <= bottom - 16.0,
            "{width}x{height}: asked for a reason, the note is from {note_top} to {note_bottom}, \
             in a pane from {top} to {bottom}"
        );
        // the other exam's item of the same number, opened at once (as a run's notice opens the
        // review of its exam): the pane's top again
        h.shell.select_exam(&other);
        h.shell.set_lane(Lane::Identity);
        h.shell.select_item(Some(id));
        screenshot::capture(&window);
        assert_eq!(
            first_in_pane(ui),
            first,
            "{width}x{height}: the next item opens scrolled"
        );
    }
}

/// The label of the decision pane's first control: its topmost button, the leftmost of a row.
fn first_control(ui: &AppWindow) -> String {
    use i_slint_backend_testing::{AccessibleRole, ElementQuery};
    let [left, top, right, bottom] = decision_pane(ui);
    ElementQuery::from_root(ui)
        .match_descendants()
        .match_accessible_role(AccessibleRole::Button)
        .find_all()
        .into_iter()
        .filter(|e| {
            let p = e.absolute_position();
            (left..right).contains(&p.x) && (top..bottom).contains(&p.y)
        })
        .min_by(|a, b| {
            let (p, q) = (a.absolute_position(), b.absolute_position());
            p.y.total_cmp(&q.y).then(p.x.total_cmp(&q.x))
        })
        .and_then(|e| e.accessible_label())
        .map(|l| l.to_string())
        .expect("a control in the decision pane")
}

#[test]
fn req_a11_real_backend_tab_brings_the_pane_controls_into_view_and_a_reason_folds_the_list() {
    // With every reason listed, the decision pane of an override runs past an 800 px window:
    // Tab took the keyboard to controls under the status bar, the note among them, where nobody
    // saw it. The list grows where it is; each control the keyboard reaches, on to the note and
    // back to the pane's first control, comes into view whole, its focus ring with it, also
    // from a pane scrolled to its top by hand and Accept too once a reason and its note are
    // given; and a reason chosen folds the list back to the first reasons and the chosen one.
    // For a mark and for an identity, whose candidates the pane scrolls away.
    use shell_slint::screenshot;
    use shell_slint::ui::Theme;
    use slint::platform::{Key, WindowEvent};
    use support::a11::{chord, special};
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "pane-keys",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let app = AppBackend::project(&built.exam_dir, "principal:a11").expect("open");
    let (h, window) = drawn(app, 1280, 800);
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    h.shell.navigate(Page::Review);
    screenshot::capture(&window);
    // the control whose focus ring is drawn: the ring is 2 px wide and 2 px off the control's
    // edge, so the pixel 3 px left of the control's middle is the ring's colour
    let focus = ui.global::<Theme>().get_focus();
    let [left, top, right, bottom] = decision_pane(ui);
    let ringed = || {
        screenshot::capture(&window);
        let px = screenshot::capture(&window);
        let w = window.size().width as usize;
        let near = |a: u8, b: u8| a.abs_diff(b) <= 16;
        i_slint_backend_testing::ElementQuery::from_root(ui)
            .match_descendants()
            .find_all()
            .into_iter()
            .filter(|e| {
                use i_slint_backend_testing::AccessibleRole as R;
                !matches!(
                    e.accessible_role(),
                    None | Some(R::None) | Some(R::Text) | Some(R::Image)
                )
            })
            .find_map(|e| {
                let (p, s) = (e.absolute_position(), e.size());
                let (x, y) = (p.x - 3.0, p.y + s.height / 2.0);
                if !(left..right).contains(&x) || !(top..bottom).contains(&y) {
                    return None;
                }
                let c = px[y as usize * w + x as usize];
                (near(c.r, focus.red()) && near(c.g, focus.green()) && near(c.b, focus.blue()))
                    .then(|| {
                        let label = e.accessible_label().unwrap_or_default().to_string();
                        (label, p.y, p.y + s.height)
                    })
            })
    };
    // Tab, or Shift+Tab, until the keyboard is on `end`: each control it reaches is drawn whole
    // in the pane, with its ring; the controls reached, in order
    let walk = |back: bool, end: &str| {
        let mut reached: Vec<String> = Vec::new();
        while reached.last().map(String::as_str) != Some(end) {
            assert!(
                reached.len() < 40,
                "the keyboard never reached {end:?}: {reached:?}"
            );
            if back {
                chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
            } else {
                special(ui, Key::Tab);
            }
            let (label, from, to) = ringed().unwrap_or_else(|| {
                panic!("after {reached:?}, the keyboard went to a control nobody sees")
            });
            assert!(
                from >= top - 0.5 && to <= bottom + 0.5,
                "{label:?} took the keyboard from {from} to {to}, in a pane from {top} to {bottom}"
            );
            reached.push(label);
        }
        reached
    };
    for (lane, kind) in [
        (Lane::Marks, ReviewKind::Mark),
        (Lane::Identity, ReviewKind::Identity),
    ] {
        let (id, d) = an_override(&h, lane, kind);
        h.shell.set_lane(lane);
        h.shell.select_item(Some(id));
        screenshot::capture(&window);
        let start = first_control(ui);
        h.shell.choose(d);
        screenshot::capture(&window);
        let it = h.item(id);
        // the switch, from the note: Shift+Tab passes the rescan, escalate and defer buttons, and
        // a mark's group button when it can be pressed (Accept waits for a reason and takes no
        // keyboard)
        click(ui, &one(ui, NOTE));
        screenshot::capture(&window);
        let group = rv.get_kind() == 0 && rv.get_group_enabled();
        let buttons = 2 + usize::from(rv.get_has_scan()) + usize::from(group);
        for _ in 0..=buttons {
            chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
        }
        screenshot::capture(&window);
        let shown = first_in_pane(ui);
        key(ui, " ");
        screenshot::capture(&window);
        one(ui, "Fewer reasons");
        assert_eq!(
            with_prefix(ui, "Reason: ").len(),
            it.reasons.len(),
            "{lane:?}: every reason listed"
        );
        assert_eq!(
            first_in_pane(ui),
            shown,
            "{lane:?}: every reason listed, the pane moved"
        );
        // on from the reason in the switch's place to the note, and back to the pane's first
        // control
        walk(false, NOTE);
        walk(true, &start);
        // a reason chosen: the list folds to the first reasons and the chosen one
        one(ui, "Reason: Other").invoke_accessible_default_action();
        screenshot::capture(&window);
        let mut first: Vec<String> = it.reasons.iter().take(4).cloned().collect();
        if !first.iter().any(|r| r == "OTHER") {
            first.push("OTHER".into());
        }
        let shown: Vec<String> = with_prefix(ui, "Reason: ")
            .into_iter()
            .map(|(l, _)| l)
            .collect();
        let mut wanted: Vec<String> = first
            .iter()
            .map(|r| format!("Reason: {}", words(r)))
            .collect();
        wanted.sort();
        assert_eq!(shown, wanted, "{lane:?}: the reasons once Other is chosen");
        let more = format!("{} more reasons…", it.reasons.len() - first.len());
        one(ui, &more);
        one(ui, "Write why in the note");
        let (note_top, note_bottom) = span(ui, NOTE);
        assert!(
            note_top >= top && note_bottom <= bottom - 16.0,
            "{lane:?}: the note asked for is from {note_top} to {note_bottom}, in a pane from \
             {top} to {bottom}"
        );
        // the note written, Accept takes the keyboard too. Every reason listed again, back to
        // the pane's first control, the pane scrolled to its top by hand, and on to the note:
        // Accept and the reasons under the pane's first screen come into view as they are
        // reached
        click(ui, &one(ui, NOTE));
        one(ui, NOTE).set_accessible_value("Synthetic note");
        one(ui, &more).invoke_accessible_default_action();
        screenshot::capture(&window);
        let accept = rv.get_accept_label().to_string();
        walk(true, &start);
        ui.window().dispatch_event(WindowEvent::PointerScrolled {
            position: slint::LogicalPosition::new((left + right) / 2.0, (top + bottom) / 2.0),
            delta_x: 0.0,
            delta_y: 2000.0,
        });
        screenshot::capture(&window);
        let reached = walk(false, NOTE);
        assert!(
            reached.contains(&accept),
            "{lane:?}: the keyboard passed {accept:?} by: {reached:?}"
        );
    }
}

fn joined(paths: &[std::path::PathBuf]) -> String {
    paths
        .iter()
        .map(|p| p.to_str().expect("utf-8 path"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Reads the typed workbooks; a small synthetic class may not tell a learning objective's
/// questions apart (the equal split is never assumed), and then the refusal names the objective
/// and suggests its split, which the instructor gives as an explicit choice.
fn read_export_with_suggested_points(ui: &AppWindow) {
    one(ui, "Read export").invoke_accessible_default_action();
    settle();
    let rm = ui.global::<RemarkVM>();
    let message = || ui.global::<App>().get_message().to_string();
    if !rm.get_refused() {
        // a class large enough to tell every question apart
        assert!(rm.get_has(), "{}", message());
        return;
    }
    assert!(
        rm.get_refusal().contains("learning objective")
            && rm.get_refusal().contains("split equally"),
        "{}",
        rm.get_refusal()
    );
    assert!(!rm.get_suggestion().is_empty(), "the split is suggested");
    one(ui, "Use the suggested points").invoke_accessible_default_action();
    settle();
    assert!(rm.get_has() && !rm.get_refused(), "{}", message());
}

/// The ink of the last line of the text `v` in a drawn window `width` pixels wide: the left and
/// right edges of what differs by more than 40 on a channel from the colour 4 px left of `v`
/// beside that line, in the band from 16 px to 2 px above `v`'s foot.
fn last_line_ink(
    px: &[slint::Rgb8Pixel],
    width: u32,
    v: &i_slint_backend_testing::ElementHandle,
) -> (f32, f32) {
    settle();
    let at = |x: f32, y: f32| {
        let c = px[y as usize * width as usize + x as usize];
        (c.r, c.g, c.b)
    };
    let (p, s) = (v.absolute_position(), v.size());
    let foot = p.y + s.height;
    let paper = at(p.x - 4.0, foot - 9.0);
    let inked = |x: i32| {
        ((foot - 16.0) as i32..(foot - 2.0) as i32).any(|y| {
            let c = at(x as f32, y as f32);
            c.0.abs_diff(paper.0) > 40 || c.1.abs_diff(paper.1) > 40 || c.2.abs_diff(paper.2) > 40
        })
    };
    let columns = p.x.floor() as i32..(p.x + s.width).ceil() as i32;
    let (Some(left), Some(right)) = (
        columns.clone().find(|&x| inked(x)),
        columns.rev().find(|&x| inked(x)),
    ) else {
        panic!(
            "{:?}: no ink in its last line",
            v.accessible_label().unwrap_or_default().as_str()
        );
    };
    (left as f32, right as f32 + 1.0)
}

#[test]
fn req_a11_real_a_wrapped_remark_fact_starts_its_lines_at_its_left_edge() {
    // Drawn with real fonts at 1280 × 800, Setup's Remark import says where a version's points
    // came from in a fact two lines long, and both lines kept the right edge of the facts around
    // it: the second started far right of the first, "allow)" alone at the end. A fact that wraps
    // starts its lines at its left edge, as a paragraph does.
    use shell_slint::screenshot;
    use support::synthetic_remark as remark;
    let dir = tempfile::tempdir().expect("temp dir");
    // the whole quiz and its three workbooks, as the screenshots' workspace has them: rows
    // enough for the totals to allow one split of each group's points, which the fact says at
    // length
    let built = synth::build(&synth::QUIZ, dir.path());
    let books = remark::write_books_with(&synth::QUIZ, &dir.path().join("remark"), true);
    let app = AppBackend::project(&built.exam_dir, "principal:a11").expect("open");
    let (h, window) = drawn(app, 1280, 800);
    let ui = &h.ui;
    click(ui, &tab(ui, "Setup"));
    click(ui, &one(ui, "Import from Remark export…"));
    one(ui, "Remark workbooks").set_accessible_value(joined(&books));
    read_export_with_suggested_points(ui);
    let points = ui
        .global::<RemarkVM>()
        .get_facts()
        .iter()
        .find(|f| f.label == "Points")
        .expect("the import's Points fact")
        .value;
    assert!(
        points.starts_with("from the learning-objective groups"),
        "{points}"
    );
    let v = one(ui, &points);
    let (p, s) = (v.absolute_position(), v.size());
    assert!(
        p.x >= 0.0 && p.y >= 0.0 && p.x + s.width <= 1280.0 && p.y + s.height <= 800.0,
        "the fact at x {}..{}, y {}..{}, outside the window",
        p.x,
        p.x + s.width,
        p.y,
        p.y + s.height
    );
    assert!(
        s.height > 30.0,
        "the fact on one line, {} px high",
        s.height
    );
    let px = screenshot::capture(&window);
    let (start, _) = last_line_ink(&px, window.size().width, &v);
    assert!(
        start - p.x <= 3.0,
        "the fact's last line starts at x {start}, {} px right of its left edge",
        start - p.x
    );
}

#[test]
fn req_a11_real_backend_grades_live_through_pump() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        folder: "live-quiz",
        ..MIDTERM
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let def = synth::definition(&spec);
    let (tx, rx) = std::sync::mpsc::channel::<JobEvent>();
    let req = GradeRequest {
        definition: def.clone(),
        inputs: vec![scans],
        key_sheets: Vec::new(),
        options: omr_app::GradeOptions {
            threads: 2,
            project_dir: Some(dir.path().join("live-quiz/project.omrproj")),
            snapshot_utc: Some(synth::SNAPSHOT.into()),
            operator: "principal:a11".into(),
            max_pages: None,
            cancel: Default::default(),
        },
        export_to: None,
    };
    let cancel = req.options.cancel.clone();
    // the test plays the binary's part: it owns the worker thread
    let worker = std::thread::spawn(move || run_grading(req, tx));
    let h = harness(AppBackend::grading(&def, rx, cancel, None, "principal:a11"));
    let ui = &h.ui;
    h.shell.navigate(Page::Scan);
    assert!(
        ui.global::<ScanVM>().get_available(),
        "the live batch shows at once"
    );
    // nothing reviewable exists before the project does: honest empty states
    assert!(h.app.borrow().results(&h.exam).is_none());
    assert!(h.app.borrow().exam_setup(&h.exam).is_none());
    let t0 = Instant::now();
    while h.app.borrow().grading_in_progress() {
        assert!(
            t0.elapsed() < Duration::from_secs(300),
            "grading did not finish"
        );
        if h.app.borrow_mut().pump() {
            h.shell.refresh_all();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    worker.join().expect("worker");
    h.shell.refresh_all();
    assert_eq!(h.app.borrow().grading_error(), None);
    let sc = ui.global::<ScanVM>();
    assert!(!sc.get_running());
    assert_eq!(sc.get_pages_value(), "8");
    assert!(sc.get_batch_label().contains("complete"));
    // the finished project opened: thumbnails carry booklet serials and real page images
    let batch = h.app.borrow().batch_progress(&h.exam).expect("batch");
    assert_eq!(batch.pages_done, 8);
    assert!(batch.thumbnails.iter().all(|t| t.image.is_some()));
    assert!(batch.thumbnails.iter().all(|t| t.serial.len() == 4));
    let results = h
        .app
        .borrow()
        .results(&h.exam)
        .expect("results after grading");
    assert_eq!(results.stats.students, 8);
    let d = h.app.borrow().dashboard();
    assert_eq!(d.exams.len(), 1);
    assert_eq!(d.exams[0].sheets_scanned, 8);
    assert!(d.stats.throughput_pages_per_sec.is_some());
}

/// CR-04, SEC-12: the real key replaces an inferred one from Setup ("Replace key…", a key file
/// path, "Replace and rescore"), audited and rescored; and a project whose snapshot was edited
/// outside the app is not opened, with the SYS-011 reason and what to do, never "close the
/// other program".
#[test]
fn req_a11_real_backend_replaces_the_key_from_setup_and_names_a_tampered_project() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("bare-quiz/project.omrproj");
    let def = synth::definition(&spec);
    grade(&def, &scans, &project);
    // the instructor's key file (one column per form)
    let mut csv = format!("question,{}\n", def.forms.join(","));
    for q in 0..def.questions {
        csv.push_str(&(q + 1).to_string());
        for f in 0..def.forms.len() {
            csv.push(',');
            csv.push(char::from(b'A' + synth::key(&spec, f, q)));
        }
        csv.push('\n');
    }
    let key = dir.path().join("key.csv");
    std::fs::write(&key, csv).unwrap();
    {
        let h = harness(AppBackend::project(&project, "principal:a11").expect("open"));
        let ui = &h.ui;
        let before = h.app.borrow().results(&h.exam).expect("results").key_label;
        assert!(before.to_uppercase().contains("INFERRED"), "{before}");
        h.shell.navigate(Page::Setup);
        one(ui, "Replace key…").invoke_accessible_default_action();
        one(ui, "Key file").set_accessible_value(key.to_str().unwrap());
        one(ui, "Replace and rescore").invoke_accessible_default_action();
        settle();
        let msg = ui.global::<App>().get_message().to_string();
        assert!(
            msg.contains("in force") && msg.contains("rescored"),
            "{msg}"
        );
        let after = h.app.borrow().results(&h.exam).expect("results").key_label;
        assert!(!after.to_uppercase().contains("INFERRED"), "{after}");
    }
    // a snapshot edited outside the app: refused with SYS-011 and the remedy
    let session = project.join("cache").join("session.json");
    let mut v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&session).unwrap()).unwrap();
    v["definition"]["title"] = serde_json::json!("Edited outside the app");
    std::fs::write(&session, serde_json::to_vec(&v).unwrap()).unwrap();
    let Err(e) = AppBackend::project(&project, "principal:a11") else {
        panic!("a tampered project was opened");
    };
    assert!(e.contains("SYS-011") && e.contains("Restore"), "{e}");
    assert!(!e.contains("Close the other program"), "{e}");
}

/// The card's answer to "no answer key" that grades without one.
const PROVISIONAL: &str = "Grade with a provisional key (cannot be released)";

/// CR-04: a new exam from the dashboard of a workspace ("New exam", the scans; no key file,
/// so the key is inferred, as the instructor chose on the card): a bad entry is a question on
/// its field with what to type, the run is graded in the background into a new folder of the
/// workspace, and the exam opens.
#[test]
fn req_a11_real_backend_creates_an_exam_from_the_new_exam_form() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("workspace");
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11");
    app.set_spawner(spawn);
    let h = harness_for(app, ExamId("none".into()));
    let ui = &h.ui;
    assert!(ui.global::<ExamsVM>().get_can_create());
    one(ui, "New exam").invoke_accessible_default_action();
    assert!(ui.global::<ExamsVM>().get_new_open(), "the form opens");
    one(ui, "Scan files or folders").set_accessible_value(scans.to_str().unwrap());
    one(ui, "Exam title").set_accessible_value(spec.title);
    one(ui, "Course code").set_accessible_value(spec.course_code);
    // a question count that is not a number, then a key file that does not exist: questions on
    // their fields, and Grade exam waits with the reason
    let ex = ui.global::<ExamsVM>();
    one(ui, "Number of questions").set_accessible_value("thirty");
    settle_card(&h, &held);
    let field = one(ui, "Number of questions");
    let why = field
        .accessible_description()
        .unwrap_or_default()
        .to_string();
    assert!(why.contains("not a question count"), "{why}");
    assert!(
        ex.get_new_block()
            .starts_with("2 questions to answer first"),
        "{}",
        ex.get_new_block()
    );
    one(ui, "Grade exam").invoke_accessible_default_action();
    assert!(!h.app.borrow().grading_in_progress());
    one(ui, "Number of questions").set_accessible_value("30");
    one(ui, "Answer key file").set_accessible_value("/no/such/key.csv");
    settle_card(&h, &held);
    assert_eq!(ex.get_h_questions().error, "");
    let why = ex.get_h_key().error.to_string();
    assert!(why.contains("check the path"), "{why}");
    one(ui, "Grade exam").invoke_accessible_default_action();
    assert!(
        !h.app.borrow().grading_in_progress(),
        "nothing graded while a question is open"
    );
    // no key file: the card asks, and the key is inferred only as chosen
    one(ui, "Answer key file").set_accessible_value("");
    settle_card(&h, &held);
    click(ui, &one(ui, PROVISIONAL));
    one(ui, "Grade exam").invoke_accessible_default_action();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("Grading 6 scan files") && msg.contains("inferred"),
        "{msg}"
    );
    assert!(!ui.global::<ExamsVM>().get_new_open(), "the form closes");
    assert_eq!(ui.global::<App>().get_page(), Page::Scan);
    assert!(
        h.app.borrow().create_exam_blocker().is_some(),
        "one run at a time"
    );
    // before the first page is read nothing is invented: no share, time or estimate, and the
    // run is not "complete"
    let sc = ui.global::<ScanVM>();
    assert!(sc.get_running());
    let tiles = [
        sc.get_auto_value(),
        sc.get_first_value(),
        sc.get_remaining_value(),
    ];
    assert_eq!(tiles.map(|t| t.to_string()), ["–", "–", "–"]);
    assert_eq!(sc.get_auto_caption(), "questions · AR\u{a0}–");
    assert_eq!(sc.get_remaining_caption(), "reading inputs");
    run_held(&h, &held);
    // the status line no longer says the run is grading
    let msg = ui.global::<App>().get_message().to_string();
    assert!(!msg.starts_with("Grading "), "{msg}");
    assert_eq!(h.app.borrow().grading_error(), None);
    let project = ws.join("cs-213-quiz-1/project.omrproj");
    assert!(
        project.exists(),
        "graded into a new folder of the workspace"
    );
    let d = h.app.borrow().dashboard();
    assert_eq!(d.exams.len(), 1);
    assert_eq!(d.exams[0].sheets_scanned, 6);
    let exam = h.app.borrow().default_exam().expect("the new exam");
    let results = h.app.borrow().results(&exam).expect("results");
    assert!(
        results.key_label.to_uppercase().contains("INFERRED"),
        "{}",
        results.key_label
    );
    assert_eq!(
        h.app.borrow().create_exam_blocker(),
        None,
        "the next exam can start"
    );
    // an inferred key is no key in force: the drawer's key row is a warning, not a check
    h.shell.refresh_all();
    let drawer = ui.global::<ExamsVM>().get_drawer();
    assert!(!drawer.key_ok, "{}", drawer.key_status);
}

/// C7: the New exam form's *Key sheets* field. The instructor's key sheets named there are read
/// with the exam as key sheets (never graded as students), their originals stored, the run held
/// until the key is confirmed in Setup; the confirmation publishes a key version whose source is
/// the key sheets, naming both scans.
#[test]
fn req_a11_real_backend_new_exam_reads_the_named_key_sheets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        ..synth::BARE
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
    let ws = dir.path().join("exams");
    std::fs::create_dir_all(&ws).expect("workspace");
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::workspace(&ws, "principal:a11-instructor");
    app.set_spawner(spawn);
    let h = harness_for(app, ExamId("none".into()));
    let ui = &h.ui;
    tall(ui);
    one(ui, "New exam").invoke_accessible_default_action();
    one(ui, "Scan files or folders").set_accessible_value(scans.to_str().unwrap());
    one(ui, "Exam title").set_accessible_value(spec.title);
    one(ui, "Course code").set_accessible_value(spec.course_code);
    one(ui, "Number of questions").set_accessible_value("30");
    // the field, not the exams table's column of the same name
    by_label(ui, "Versions")
        .into_iter()
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::TextInput))
        .expect("the Versions field")
        .set_accessible_value("A, B");
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    one(ui, "Key sheets").set_accessible_value(&both);
    // the key sheets give the key: no question about it
    settle_card(&h, &held);
    assert_eq!(ui.global::<ExamsVM>().get_new_block(), "");
    one(ui, "Grade exam").invoke_accessible_default_action();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("Grading 6 scan files") && msg.contains("read from the key sheets"),
        "{msg}"
    );
    run_held(&h, &held);
    assert_eq!(h.app.borrow().grading_error(), None);
    let exam = h.app.borrow().default_exam().expect("the new exam");
    let state = |h: &Harness| {
        h.app
            .borrow()
            .with_project(&exam, |p| {
                let ks = &p.session.key_sheets;
                (
                    ks.sheets.len(),
                    ks.sheets.iter().all(|k| k.declared && k.usable()),
                    p.session.booklets.len(),
                    p.session.key_unconfirmed(),
                    p.scoring.is_some(),
                )
            })
            .expect("project")
    };
    assert_eq!(
        state(&h),
        (2, true, 6, true, false),
        "two named key sheets, six students, held until confirmed"
    );
    // confirmed in Setup, as the message says
    h.shell.navigate(Page::Setup);
    let su = ui.global::<SetupVM>();
    assert!(su.get_has_keysheets());
    one(ui, "Confirm every version").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("Key confirmed") && msg.contains("published from the key sheets"),
        "{msg}"
    );
    let (sheets, declared, booklets, unconfirmed, scored) = state(&h);
    assert_eq!((sheets, declared, booklets), (2, true, 6));
    assert!(!unconfirmed && scored, "scored once the key is confirmed");
    let provenance = h
        .app
        .borrow()
        .with_project(&exam, |p| {
            let ev: Vec<_> = p
                .store()
                .expect("store")
                .events()
                .expect("events")
                .into_iter()
                .filter(|e| {
                    e.event_type == "KeyVersionPublished" && e.payload["source"] == "key_sheet"
                })
                .collect();
            let n = ev
                .last()
                .and_then(|e| e.payload["scans"].as_array().map(Vec::len))
                .unwrap_or(0);
            (ev.len(), n)
        })
        .expect("project");
    assert_eq!(provenance, (1, 2), "the key version names both key sheets");
}

/// The labels of the key-sheet rows of the version shown ("Question 7 version A: …"), from
/// the view-model (a list view instantiates only the rows in view).
fn key_rows(ui: &AppWindow) -> Vec<String> {
    ui.global::<SetupVM>()
        .get_ks_rows()
        .iter()
        .map(|r| r.label.to_string())
        .collect()
}

/// A window tall enough for every key-sheet row to be instantiated, so each row's choices can
/// be driven through their labels.
fn tall(ui: &AppWindow) {
    ui.window().set_size(slint::PhysicalSize::new(1440, 2400));
}

/// §10.1 (CR-11): an exam graded with the instructor's key sheets (named, no key file) is held
/// until the key is confirmed, and the confirmation is taken in Setup through accessible
/// labels. The key sheets are listed on Scan as key sheets, never as students; Results says
/// why there is nothing yet and leads to Setup; the three rows of version A that wait for a
/// decision (two marks, no mark, a faint mark) are highlighted and block the confirmation
/// until each is decided; version A is confirmed alone (still held), then version B lifts the
/// hold. The confirmation is recorded with the operator and the scans, and the scores equal
/// grading the same students with the same key as a file.
#[test]
fn req_a11_real_backend_confirms_the_key_from_key_sheets() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        ..synth::FINAL
    };
    let built = synth::build_with_key_sheets(&spec, dir.path());
    let h =
        harness(AppBackend::project(&built.exam_dir, "principal:a11-instructor").expect("open"));
    let ui = &h.ui;
    tall(ui);

    // held: nothing is scored; Results says why and leads to Setup
    assert!(h.app.borrow().results(&h.exam).is_none());
    let hold = h.app.borrow().hold(&h.exam).expect("held");
    assert!(hold.contains("not confirmed"), "{hold}");
    tab(ui, "Results").invoke_accessible_default_action();
    assert!(!ui.global::<ResultsVM>().get_available());
    assert_eq!(
        ui.global::<ResultsVM>().get_empty_title(),
        "Results wait for the key"
    );
    one(ui, "Confirm the key in Setup").invoke_accessible_default_action();
    assert_eq!(ui.global::<App>().get_page(), Page::Setup);
    // the exams drawer says the same: the key waits (the hold is no ERROR exception that a
    // review decision lifts), the key row is no check, and its action leads to Setup
    click(ui, &tab(ui, "Exams"));
    let drawer = ui.global::<ExamsVM>().get_drawer();
    assert_eq!(drawer.callout_title, "Key waits for confirmation");
    assert!(
        drawer.callout_text.contains("confirm it in Setup")
            && !drawer.callout_text.contains("ERROR exception"),
        "{}",
        drawer.callout_text
    );
    assert!(!drawer.key_ok, "{}", drawer.key_status);
    click(ui, &one(ui, "Confirm the key in Setup"));
    assert_eq!(ui.global::<App>().get_page(), Page::Setup);
    assert!(ui.global::<SetupVM>().get_ks_open());

    // Scan: the two key sheets are listed as key sheets, never as students
    h.shell.navigate(Page::Scan);
    let keys: Vec<String> = with_prefix(ui, "Key sheet ")
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    for v in ["A", "B"] {
        assert!(
            keys.iter()
                .any(|l| l.contains(&format!("version {v}, not a student"))
                    && l.contains("waits for your confirmation")),
            "{keys:?}"
        );
    }
    assert!(with_prefix(ui, "Sheet ").len() <= spec.sheets);
    let recon: Vec<(String, String)> = ui
        .global::<ScanVM>()
        .get_recon()
        .iter()
        .map(|kv| (kv.label.to_string(), kv.value.to_string()))
        .collect();
    assert!(
        recon.contains(&("Key sheets, not students".into(), "2".into())),
        "{recon:?}"
    );
    assert!(
        recon.contains(&("Booklets".into(), spec.sheets.to_string())),
        "{recon:?}"
    );
    assert_eq!(ui.global::<ScanVM>().get_key_sheet_count(), 2);
    let activity: Vec<String> = ui
        .global::<ScanVM>()
        .get_activity()
        .iter()
        .map(|a| a.to_string())
        .collect();
    assert_eq!(
        activity.iter().filter(|a| a.starts_with("KEY ")).count(),
        2,
        "{activity:?}"
    );

    // Setup opens on the key summary of the held exam; version A's three rows wait
    h.shell.navigate(Page::Setup);
    let su = ui.global::<SetupVM>();
    assert!(su.get_ks_open() && su.get_ks_pending());
    assert!(
        su.get_ks_source().contains("not confirmed"),
        "{}",
        su.get_ks_source()
    );
    let rows = key_rows(ui);
    assert_eq!(rows.len(), usize::from(synth::QUESTIONS), "{rows:?}");
    let waiting: Vec<&String> = rows
        .iter()
        .filter(|l| l.contains("needs your decision"))
        .collect();
    assert_eq!(waiting.len(), 3, "{waiting:?}");
    let row = |q: u16| {
        rows.iter()
            .find(|l| l.starts_with(&format!("Question {} version A:", q + 1)))
            .cloned()
            .unwrap_or_default()
    };
    assert!(
        row(synth::KEY_SHEET_MULTI).contains("several marks"),
        "{}",
        row(synth::KEY_SHEET_MULTI)
    );
    assert!(
        row(synth::KEY_SHEET_BLANK).contains("no mark"),
        "{}",
        row(synth::KEY_SHEET_BLANK)
    );
    assert!(
        row(synth::KEY_SHEET_FAINT).contains("needs your decision"),
        "{}",
        row(synth::KEY_SHEET_FAINT)
    );
    // every row carries its scan, straightened, with the marks outlined
    let sum = h.app.borrow().key_sheets(&h.exam).expect("summary");
    assert!(
        sum.versions[0]
            .rows
            .iter()
            .all(|r| r.crop.as_ref().is_some_and(|c| c.width > 2 * c.height))
    );
    // confirming waits for the three decisions
    let confirm = one(ui, "Confirm version A");
    assert_eq!(confirm.accessible_enabled(), Some(false));
    confirm.invoke_accessible_default_action();
    assert!(
        h.app.borrow().results(&h.exam).is_none(),
        "nothing confirmed yet"
    );
    // the instructor decides: the intended answer for the double mark and the faint mark,
    // void for the empty row
    let k = |q: u16| letter(synth::key(&spec, 0, q));
    let q = |x: u16| format!("Q{:02}", x + 1);
    one(
        ui,
        &format!(
            "{} version A answer {}",
            q(synth::KEY_SHEET_MULTI),
            k(synth::KEY_SHEET_MULTI)
        ),
    )
    .invoke_accessible_default_action();
    one(ui, &format!("{} version A void", q(synth::KEY_SHEET_BLANK)))
        .invoke_accessible_default_action();
    one(
        ui,
        &format!(
            "{} version A answer {}",
            q(synth::KEY_SHEET_FAINT),
            k(synth::KEY_SHEET_FAINT)
        ),
    )
    .invoke_accessible_default_action();
    assert!(
        key_rows(ui)
            .iter()
            .all(|l| !l.contains("needs your decision"))
    );
    let confirm = one(ui, "Confirm version A");
    assert_eq!(confirm.accessible_enabled(), Some(true));
    confirm.invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("Version A confirmed") && msg.contains("B waits"),
        "{msg}"
    );
    assert!(
        h.app.borrow().results(&h.exam).is_none(),
        "still held until B"
    );

    // version B: every row read; confirming it publishes the key and scores the exam
    one(ui, "Key sheets version B, ready to confirm").invoke_accessible_default_action();
    assert_eq!(su.get_ks_version_letter(), "B");
    one(ui, "Confirm version B").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("Key confirmed") && msg.contains("published"),
        "{msg}"
    );
    let r = h.app.borrow().results(&h.exam).expect("scored");
    assert_eq!(r.stats.students, spec.sheets as u32);
    assert!(r.key_label.contains("in force"), "{}", r.key_label);
    assert!(h.app.borrow().hold(&h.exam).is_none());
    // the confirmation is recorded with the operator and the key-sheet scans
    let (confirmations, voided) = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            let ks = &p.session.key_sheets;
            let c: Vec<(String, usize)> = ks
                .confirmed
                .iter()
                .map(|c| (c.by.clone(), c.scans.len()))
                .collect();
            let k = p.session.key.as_ref().expect("key");
            (
                c,
                k.forms[0][usize::from(synth::KEY_SHEET_BLANK)] == omr_app::model::KeyCell::Void,
            )
        })
        .expect("project");
    assert_eq!(
        confirmations,
        vec![
            ("principal:a11-instructor".to_string(), 1),
            ("principal:a11-instructor".to_string(), 1)
        ]
    );
    assert!(voided, "the empty row was voided as decided");
    // the scores equal grading the same students with the same key as a file
    let mut def = synth::definition(&spec);
    def.key = omr_app::KeySource::Provided {
        forms: (0..2)
            .map(|f| omr_app::FormKey {
                form: ["A", "B"][f].into(),
                answers: (0..synth::QUESTIONS)
                    .map(|q| {
                        if f == 0 && q == synth::KEY_SHEET_BLANK {
                            "*".to_string()
                        } else {
                            letter(synth::key(&spec, f, q))
                        }
                    })
                    .collect(),
            })
            .collect(),
    };
    def.exam_id = def.derived_exam_id();
    let filed = dir.path().join("with-key-file/project.omrproj");
    grade(
        &def,
        &dir.path().join(format!("scans-{}", spec.folder)),
        &filed,
    );
    let other = ExamProject::open_read_only(&filed).expect("reopen");
    let pct = |p: &ExamProject| -> Vec<String> {
        let sc = p.scoring.as_ref().expect("scoring");
        let run = sc.run.as_ref().expect("run");
        run.students
            .iter()
            .map(|s| format!("{:?}", s.final_pct))
            .collect()
    };
    let ours = h.app.borrow().with_project(&h.exam, pct).expect("project");
    assert_eq!(
        ours,
        pct(&other),
        "the same scores as with the key as a file"
    );
}

/// §10.1 in Setup: "Read key from answer sheet…" reads the instructor's key-sheet files for an
/// exam graded with an inferred key, shows the key they give (nothing changes yet) and, once
/// confirmed, makes them the exam's own key sheets (C7: their originals stored with the scans,
/// the key version published with the key sheets as its source and the instructor's name), no
/// longer INFERRED. A student's sheet named as a key sheet gives no key: its grid shows no
/// key-sheet marker (never a wrong key).
#[test]
fn req_a11_real_backend_reads_a_key_from_answer_sheets_in_setup() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        ..synth::QUIZ
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("quiz/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
    let h = harness(AppBackend::project(&project, "principal:a11-instructor").expect("open"));
    let ui = &h.ui;
    tall(ui);
    let su = ui.global::<SetupVM>();
    let inferred = |h: &Harness| {
        h.app
            .borrow()
            .results(&h.exam)
            .expect("results")
            .key_label
            .to_uppercase()
            .contains("INFERRED")
    };
    assert!(inferred(&h));
    h.shell.navigate(Page::Setup);
    assert!(!su.get_has_keysheets());

    // a student's sheet named as a key sheet: refused, the key is untouched
    one(ui, "Read key from answer sheet…").invoke_accessible_default_action();
    assert!(su.get_ks_bar_open());
    one(ui, "Key-sheet files").set_accessible_value(scans.join("scan-000.jpg").to_str().unwrap());
    one(ui, "Read key sheets").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("No key could be read"), "{msg}");
    assert!(su.get_ks_open());
    assert_eq!(su.get_ks_scans().row_count(), 1);
    assert_ne!(su.get_ks_scans().row_data(0).unwrap().refusal, "");
    assert_eq!(
        one(ui, "Confirm").accessible_enabled(),
        Some(false),
        "nothing to confirm"
    );
    one(ui, "Put aside").invoke_accessible_default_action();
    assert!(ui.global::<App>().get_message().contains("unchanged"));
    assert!(inferred(&h));

    // the same sheet beside the instructor's two key sheets: nothing is confirmed. Regression:
    // both versions said Confirmed, and the exam kept its key
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    let mixed = format!("{both};{}", scans.join("scan-000.jpg").to_str().unwrap());
    // nor is version A alone, in an exam without a confirmed key for version B
    let only_a = keys[0].to_str().unwrap();
    for (files, confirm, says) in [
        (
            &*mixed,
            "Confirm every version",
            "scan-000.jpg page 1 cannot be used as a key sheet (its row says why), so the exam \
             keeps its key: ",
        ),
        (
            only_a,
            "Confirm version A",
            "Version B has no key sheet among these files and the exam has no confirmed key for it",
        ),
    ] {
        one(ui, "Read key from answer sheet…").invoke_accessible_default_action();
        one(ui, "Key-sheet files").set_accessible_value(files);
        one(ui, "Read key sheets").invoke_accessible_default_action();
        settle();
        let of_b = "Version B: no key sheet among these files; the exam has no confirmed key for \
                    it: read its key sheet too";
        let noted = su.get_ks_notes().iter().any(|n| n == of_b);
        assert_eq!(noted, files == only_a);
        one(ui, confirm).invoke_accessible_default_action();
        settle();
        let msg = ui.global::<App>().get_message().to_string();
        assert!(msg.starts_with(says), "{msg}");
        assert_eq!(shell_slint::words::technical(&msg), None, "{msg}");
        assert!(!su.get_ks_confirmed() && inferred(&h));
        one(ui, "Put aside").invoke_accessible_default_action();
    }

    // the instructor's two key sheets
    one(ui, "Read key from answer sheet…").invoke_accessible_default_action();
    one(ui, "Key-sheet files").set_accessible_value(&both);
    one(ui, "Read key sheets").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("version A and B") && msg.contains("nothing changes until you confirm"),
        "{msg}"
    );
    assert!(su.get_ks_open() && su.get_ks_preview());
    assert!(
        su.get_ks_source().contains("not confirmed"),
        "{}",
        su.get_ks_source()
    );
    assert!(inferred(&h), "nothing changes before the confirmation");
    let rows = key_rows(ui);
    assert_eq!(rows.len(), usize::from(synth::QUESTIONS));
    assert!(rows.iter().all(|l| l.contains(", read, key ")), "{rows:?}");
    one(ui, "Confirm every version").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(
        msg.contains("in force") && msg.contains("confirmed by you"),
        "{msg}"
    );
    assert!(!inferred(&h), "the key is the instructor's now");
    assert!(
        su.get_has_keysheets(),
        "the key sheets are the exam's own now, shown confirmed"
    );
    // C7: the audited path, as with key sheets graded with the exam: the key version names its
    // source and every key-sheet scan, whose original the project stores.
    let provenance = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            let ev = p
                .store()
                .expect("store")
                .events()
                .expect("events")
                .into_iter()
                .filter(|e| {
                    e.event_type == "KeyVersionPublished" && e.payload["source"] == "key_sheet"
                })
                .collect::<Vec<_>>();
            let scans = ev
                .last()
                .and_then(|e| e.payload["scans"].as_array().cloned())
                .unwrap_or_default();
            (ev.len(), scans.len(), p.session.key_sheets.sheets.len())
        })
        .expect("project");
    assert_eq!(
        provenance,
        (1, 2, 2),
        "one key version from both key sheets"
    );
    let key: Vec<Vec<String>> = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            let k = p.session.key.as_ref().expect("key");
            k.forms
                .iter()
                .map(|f| f.iter().map(omr_app::model::KeyCell::text).collect())
                .collect()
        })
        .expect("project");
    for (f, answers) in key.iter().enumerate().take(2) {
        for (q, a) in answers.iter().enumerate() {
            assert_eq!(
                *a,
                letter(synth::key(&spec, f, q as u16)),
                "form {f} Q{}",
                q + 1
            );
        }
    }
}

/// Version A's key sheet lay in the scanned stack and its key is confirmed in Setup. When the rest
/// of the key is a guess, version B's key sheet alone completes it; when there is no other key,
/// Setup asks for that sheet. Setup said that version A had no confirmed key and refused, and that
/// the key version B did not have stays as it is.
#[test]
fn req_a11_real_setup_asks_only_for_the_key_sheet_a_version_still_needs() {
    let needed = "the exam has no confirmed key for it: read its key sheet too";
    for (guess, read, version, says) in [
        (true, 1, "A", "its key stays as it is"),
        (false, 0, "B", needed),
    ] {
        let dir = tempfile::tempdir().expect("temp dir");
        let spec = synth::Spec {
            sheets: 8,
            ..synth::QUIZ
        };
        let scans = synth::write_scans(&spec, &dir.path().join("scans"));
        let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
        std::fs::copy(&keys[0], scans.join("key-sheet-a.jpg")).expect("copy");
        let project = dir.path().join("quiz/project.omrproj");
        let mut def = synth::definition(&spec);
        // the key sheet is found by a number that no student can have
        def.id_scheme = omr_app::IdSchemeChoice::Iau;
        def.roster = None;
        if !guess {
            def.key = omr_app::KeySource::None;
        }
        grade(&def, &scans, &project);
        let mut app = AppBackend::project(&project, "principal:a11-instructor").expect("open");
        let exam = app.default_exam().expect("exam");
        app.confirm_key_sheets(&exam, Some(0), &[])
            .expect("version A");
        if guess {
            // beside another reading of its key sheet, version A's answers are no guess
            let other = synth::write_key_sheets(&spec, &dir.path().join("other"), true);
            app.read_key_sheets(&exam, &other[..1]).expect("read");
            let rows = &app.key_sheets(&exam).expect("read").versions[0].rows;
            let now: Vec<&String> = rows.iter().filter_map(|r| r.key_file.as_ref()).collect();
            assert!(
                !now.is_empty() && now.iter().all(|k| k.len() == 1),
                "{now:?}"
            );
        }
        app.read_key_sheets(&exam, &keys[read..=read])
            .expect("read");
        let others = app.key_sheets(&exam).expect("read").other_versions;
        assert_eq!(others, [(version.to_string(), says.to_string())]);
        if guess {
            let said = app.confirm_key_sheets(&exam, Some(1), &[]).expect("B");
            assert!(said.contains("in force"), "{said}");
            let whole = |p: &omr_app::ExamProject| !p.session.key.as_ref().expect("key").inferred;
            assert_eq!(app.with_project(&exam, whole), Some(true));
        }
    }
}

/// The changes made by hand to an exam's key stand when the key is then read from answer sheets in
/// Setup, also one made between the reading and the confirmation: their rows are decided, and the
/// key confirmed is the key the rows show. Regression: the rows showed what the sheet reads, and
/// the changes were in force afterwards.
#[test]
fn req_a11_real_the_key_confirmed_in_setup_is_the_key_its_rows_show() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        keyed: true,
        ..synth::QUIZ
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("quiz/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), true);
    let h = harness(AppBackend::project(&project, "principal:a11-instructor").expect("open"));
    let ui = &h.ui;
    tall(ui);
    let press = |label: &str| {
        one(ui, label).invoke_accessible_default_action();
        settle();
        ui.global::<App>().get_message().to_string()
    };
    let changed = |v: usize, q: u16| letter((synth::key(&spec, v, q) + 1) % 5);
    let change = |v: usize, q: u16| {
        let mut app = h.app.borrow_mut();
        app.set_key(&h.exam, v, u32::from(q) + 1, &changed(v, q))
            .expect("set");
    };
    // two of the three rows that wait for a decision on version A's sheet, and one of version B,
    // whose key sheet is not among the files
    let waiting = [
        synth::KEY_SHEET_MULTI,
        synth::KEY_SHEET_BLANK,
        synth::KEY_SHEET_FAINT,
    ];
    change(0, waiting[0]);
    change(0, waiting[1]);
    change(1, 2);
    h.shell.navigate(Page::Setup);
    press("Read key from answer sheet…");
    one(ui, "Key-sheet files").set_accessible_value(keys[0].to_str().expect("path"));
    let said = press("Read key sheets");
    assert!(said.contains("1 row needs your decision"), "{said}");
    let notes = ui.global::<SetupVM>().get_ks_notes();
    let of_b = "Version B: no key sheet among these files; its key stays as it is";
    assert!(notes.iter().any(|n| n == of_b));
    change(0, waiting[2]);
    h.shell.navigate(Page::Setup);
    let rows = key_rows(ui);
    for q in waiting {
        let shown = format!("decided by you, key {}", changed(0, q));
        assert!(rows[usize::from(q)].ends_with(&shown), "{rows:?}");
    }
    let said = press("Confirm version A");
    assert!(said.contains("in force"), "{said}");
    let key = h.app.borrow().with_project(&h.exam, |p| {
        let k = &p.session.key.as_ref().expect("key").forms;
        let of_a = waiting.map(|q| k[0][usize::from(q)].text());
        (of_a, k[1][2].text())
    });
    let want = (waiting.map(|q| changed(0, q)), changed(1, 2));
    assert_eq!(key.expect("project"), want);
}

/// Key sheets read in Setup whose run cannot start (the system gives no thread for it) leave the
/// exam as it was saved, without them: the status line says that the exam keeps its key and what
/// to do, and their card closes, as it does when they are put aside. It stayed open on a key that
/// was no longer there to confirm.
#[test]
fn req_a11_real_key_sheets_whose_run_cannot_start_close_their_card() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 8,
        ..synth::QUIZ
    };
    let scans = synth::write_scans(&spec, &dir.path().join("scans"));
    let project = dir.path().join("quiz/project.omrproj");
    grade(&synth::definition(&spec), &scans, &project);
    let keys = synth::write_key_sheets(&spec, &dir.path().join("keys"), false);
    let mut app = AppBackend::project(&project, "principal:a11-instructor").expect("open");
    app.set_spawner(Box::new(|_| Err("no threads left".into())));
    let h = harness(app);
    let ui = &h.ui;
    tall(ui);
    let su = ui.global::<SetupVM>();
    h.shell.navigate(Page::Setup);
    one(ui, "Read key from answer sheet…").invoke_accessible_default_action();
    let both = format!(
        "{};{}",
        keys[0].to_str().unwrap(),
        keys[1].to_str().unwrap()
    );
    one(ui, "Key-sheet files").set_accessible_value(&both);
    one(ui, "Read key sheets").invoke_accessible_default_action();
    settle();
    assert!(su.get_ks_open() && su.get_ks_preview());
    one(ui, "Confirm every version").invoke_accessible_default_action();
    settle();
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("the exam keeps the key it had"), "{msg}");
    assert!(
        h.app.borrow().key_sheets(&h.exam).is_none(),
        "the key sheets read are put aside"
    );
    assert!(!su.get_ks_open(), "the card of the key sheets put aside");
}

/// The template's digest takes one line of the Template card at 1280 × 800, as the card's other
/// values do: the digest alone, in the typeface of figures, its label saying what it is. With
/// "sha384 " before it, it wrapped to a second line in the narrow column.
#[test]
fn req_a11_real_the_template_digest_takes_one_line() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(
        &synth::Spec {
            sheets: 6,
            ..MIDTERM
        },
        dir.path(),
    );
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    ui.window().set_size(slint::LogicalSize::new(1280.0, 800.0));
    settle();
    h.shell.navigate(Page::Setup);
    let value = ui
        .global::<SetupVM>()
        .get_template()
        .iter()
        .find(|kv| kv.label == "Digest")
        .expect("the template's digest")
        .value
        .to_string();
    let shown = one(ui, &value);
    assert!(
        shown.size().height < 20.0,
        "the digest {value:?} is {} px tall",
        shown.size().height
    );
}

/// The Scan screen's tile images that are page thumbnails (wider than the 1 × 1 placeholder).
fn shown_thumbnails(ui: &AppWindow) -> usize {
    let images = ui.global::<ScanVM>().get_thumb_images();
    images.iter().filter(|i| i.size().width > 1).count()
}

#[test]
fn req_a11_real_scan_thumbnails_are_decoded_off_the_ui_thread() {
    // The first look at Scan decoded every page thumbnail on the UI thread (about 850 ms on a
    // 60-sheet exam), and so did the end of a grading run with Scan on show. With the binary's
    // spawner a worker decodes them: the screen shows at once with placeholders, and the
    // thumbnails arrive through the pump.
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 6,
        folder: "thumbs",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let (spawn, held) = held_spawner();
    let mut app = AppBackend::project(&built.project, "principal:a11").expect("open");
    app.set_spawner(spawn);
    let h = harness(app);
    let ui = &h.ui;
    tab(ui, "Scan").invoke_accessible_default_action();
    let tiles = ui.global::<ScanVM>().get_thumbs().row_count();
    assert_eq!(tiles, 6);
    assert_eq!(
        shown_thumbnails(ui),
        0,
        "placeholders while the worker decodes"
    );
    assert_eq!(held.borrow().len(), 1, "one decode job for the screen");
    // shown again before the worker is done: nothing is asked twice
    h.shell.navigate(Page::Scan);
    assert_eq!(held.borrow().len(), 1);
    assert!(!h.shell.pump(), "nothing has arrived");
    // the worker runs on its own thread; the pump fills the tiles in
    let work = held.borrow_mut().pop().expect("the decode job");
    std::thread::spawn(work).join().expect("worker");
    assert!(h.shell.pump());
    assert_eq!(shown_thumbnails(ui), tiles);
    // the thumbnails the worker made are those of the pages, as the UI thread made them
    let batch = h.app.borrow().batch_progress(&h.exam).expect("batch");
    let pages: Vec<Vec<u8>> = h
        .app
        .borrow()
        .with_project(&h.exam, |p| {
            (0..p.session.pages.len())
                .map(|i| {
                    let img = p.page_image(i).expect("page image");
                    omr_app::crops::thumbnail(&img, 120).rgba.to_vec()
                })
                .collect()
        })
        .expect("project");
    for t in &batch.thumbnails {
        let rgba = &t.image.as_ref().expect("a thumbnail").rgba;
        assert!(pages.iter().any(|p| p[..] == rgba[..]), "{}", t.serial);
    }
    // cached: shown again, nothing more to decode
    h.shell.navigate(Page::Scan);
    assert!(held.borrow().is_empty());
    assert_eq!(shown_thumbnails(ui), tiles);
}

/// Fails, naming the screen and the text, when the screen, the status line or the code help
/// shows one of `words`.
fn assert_never_shown(ui: &AppWindow, words: &[&str], screen: &str) {
    let mut texts = all_texts(ui);
    texts.push(ui.global::<App>().get_message().to_string());
    texts.push(ui.global::<ReviewVM>().get_help_text().to_string());
    for t in texts {
        if let Some(w) = words.iter().find(|w| t.contains(*w)) {
            panic!("{screen} shows {w:?} in {t:?}");
        }
    }
}

/// A real session's exam graded without a key (the key is inferred), opened in a tall window.
fn inferred_key_exam(dir: &Path) -> Harness {
    let built = synth::build(&synth::BARE, dir);
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    h.ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    h
}

/// G-2: a real session shows no control that only answers "not built yet" or names a command
/// line, on any screen or chord: the What-if, Queue filter and Rescan pull list are the demo's;
/// the Exams search filters the table; a sheet read automatically says there is nothing to
/// review.
#[test]
fn req_a11_real_backend_shows_no_control_that_is_not_built() {
    const STUB: [&str; 5] = [
        "not built yet",
        "not in the desktop shell",
        "hat-if",
        "`omr",
        "omr-desktop --",
    ];
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    for p in PAGES {
        h.shell.navigate(p);
        assert_never_shown(ui, &STUB, &format!("{p:?}"));
        for c in ["Filter the queue", "Rescan pull list", "What-if preview"] {
            assert!(by_label(ui, c).is_empty(), "{p:?} offers {c}");
        }
        // every screen chord, on every screen
        for c in ["k", "n", "r", "p", " "] {
            support::a11::chord(ui, slint::platform::Key::Control, c);
            assert_never_shown(ui, &STUB, &format!("{p:?} after Ctrl+{c:?}"));
            h.shell.navigate(p);
        }
    }
    // the search on Exams filters the table
    h.shell.navigate(Page::Exams);
    let ex = ui.global::<ExamsVM>();
    one(ui, "Search exams and courses").set_accessible_value("zzz");
    support::a11::chord(ui, slint::platform::Key::Control, "k");
    key(ui, "\n");
    assert_eq!(ex.get_rows().row_count(), 0);
    assert!(shown(ui, "No exams match"));
    one(ui, "Search exams and courses").set_accessible_value("cs213");
    key(ui, "\n");
    assert_eq!(ex.get_rows().row_count(), 1);
    assert_never_shown(ui, &STUB, "Exams searched");
    // a sheet read automatically: nothing to review, said so
    h.shell.navigate(Page::Scan);
    let auto = with_prefix(ui, "Sheet ")
        .into_iter()
        .find(|(l, _)| l.ends_with("auto-accepted"))
        .expect("an auto-accepted sheet");
    click(ui, &auto.1);
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("nothing to review"), "{msg}");
    assert_never_shown(ui, &STUB, "Scan after a sheet");
    // Roster search: with an exam only, and a number on an item that is no identity item says
    // what a number decides
    h.shell.navigate(Page::Review);
    let search = by_label(ui, "Roster search")
        .into_iter()
        .find(|e| e.accessible_role() == Some(i_slint_backend_testing::AccessibleRole::TextInput))
        .expect("the roster search field");
    search.set_accessible_value("2021001234");
    click(ui, &search);
    key(ui, "\n");
    let msg = ui.global::<App>().get_message().to_string();
    assert!(msg.contains("decides an identity item"), "{msg}");
}

/// A key file that is not there is refused in the Replace key bar: the bar stays open, the
/// reason lies inside it, whole, just under its buttons, and is the path field's description;
/// a key typed again takes it away.
#[test]
fn req_a11_real_a_key_file_not_found_is_said_in_the_replace_key_bar() {
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    click(ui, &one(ui, "Replace key…"));
    let missing = dir.path().join("no-such-key.csv");
    one(ui, "Key file").set_accessible_value(missing.to_str().unwrap());
    click(ui, &one(ui, "Replace and rescore"));
    settle();
    let why = ui.global::<App>().get_message().to_string();
    assert!(why.contains("no-such-key.csv"), "{why}");
    let line = said_in_bar(ui, &why);
    assert!(ui.global::<SetupVM>().get_key_open(), "the bar stays open");
    let field = one(ui, "Key file");
    assert_eq!(field.accessible_description().unwrap_or_default(), why);
    let (fy, fh) = (field.absolute_position().y, field.size().height);
    let ly = line.absolute_position().y;
    assert!(
        ly >= fy + fh && ly <= fy + fh + 24.0,
        "the reason at y {ly}, the field from {fy} to {}",
        fy + fh
    );
    field.set_accessible_value(dir.path().join("key.csv").to_str().unwrap());
    assert_eq!(
        by_label(ui, &why).len(),
        1,
        "only the status line says it now"
    );
    assert!(
        h.app
            .borrow()
            .results(&h.exam)
            .expect("results")
            .key_label
            .to_uppercase()
            .contains("INFERRED"),
        "the key is unchanged"
    );
}

/// Shift+Tab from the Replace key bar's field, its first control, took the keyboard to the bar's
/// own Escape scope, which draws no ring: nothing on screen showed where it was. It goes on to
/// the control before the bar, the top bar's last, whose ring shows.
#[test]
fn req_a11_real_shift_tab_out_of_the_replace_key_bar_shows_where_the_keyboard_went() {
    use shell_slint::screenshot;
    use slint::platform::Key;
    use support::a11::chord;
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&synth::BARE, dir.path());
    let app = AppBackend::project(&built.project, "principal:a11").expect("open");
    let (h, window) = drawn(app, 1280, 800);
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    click(ui, &one(ui, "Replace key…"));
    settle();
    // the pixels drawn in the focus ring's colour
    let focus = ui.global::<shell_slint::ui::Theme>().get_focus();
    let rings = || {
        screenshot::capture(&window)
            .iter()
            .filter(|p| (p.r, p.g, p.b) == (focus.red(), focus.green(), focus.blue()))
            .count()
    };
    let field = rings();
    assert!(field >= 40, "the field's ring: {field} pixels");
    chord(ui, Key::Shift, &char::from(Key::Tab).to_string());
    settle();
    let back = rings();
    assert!(
        back >= 40,
        "Shift+Tab from the field: {back} pixels of a ring"
    );
}

/// A click on the Replace key bar's background, its title, took the keyboard from its field:
/// what was typed next went nowhere. The field keeps it, as on the New-exam card.
#[test]
fn req_a11_real_a_click_on_the_replace_key_bar_leaves_the_keyboard_in_its_field() {
    use support::a11::type_text;
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    h.shell.navigate(Page::Setup);
    click(ui, &one(ui, "Replace key…"));
    settle();
    click(ui, &one(ui, "Replace key"));
    type_text(ui, "x");
    settle();
    let typed = one(ui, "Key file").accessible_value().unwrap_or_default();
    assert!(typed.contains('x'), "typed after the click: {typed:?}");
}

/// The code help (F1) of every item of a real session says what to do in this window, never
/// "see Appendix A of the specification"; the inferred key's SCO-003 says Replace key…. Its
/// notice has no scan: no paper, view chips or rescan action.
#[test]
fn req_a11_real_backend_code_help_and_notices_without_a_scan() {
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    let mut seen_sco003 = false;
    for lane in Lane::ALL {
        h.shell.set_lane(lane);
        let q = h.app.borrow().review_queue(&h.exam, lane);
        for id in q.groups.iter().flat_map(|g| &g.items).map(|i| i.id) {
            h.shell.select_item(Some(id));
            assert_never_shown(
                ui,
                &["Appendix", "specification"],
                &format!("Review item {id}"),
            );
            if h.item(id).code != "SCO-003" {
                continue;
            }
            seen_sco003 = true;
            support::a11::special(ui, slint::platform::Key::F1);
            let rv = ui.global::<ReviewVM>();
            assert!(rv.get_help_open());
            assert!(
                rv.get_help_text().contains("Replace key"),
                "{}",
                rv.get_help_text()
            );
            assert!(with_prefix(ui, "Scan crop").is_empty());
            for chrome in [
                "Add to rescan list",
                "Zoom ",
                "Registered, F2",
                "Original, F2",
            ] {
                assert!(with_prefix(ui, chrome).is_empty(), "{chrome}");
            }
            support::a11::special(ui, slint::platform::Key::F1);
        }
    }
    assert!(seen_sco003, "the inferred key's notice is queued");
}

/// A real exam keeps no original beside an item's crop (the crop is the scan itself): no chip
/// offers one, and F2 leaves the overlays on, on this item and the next.
#[test]
fn req_a11_real_backend_offers_no_original_scan_to_switch_to() {
    use slint::platform::Key;
    use support::a11::special;
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    h.shell.navigate(Page::Review);
    let id = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Marks)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.kind == ReviewKind::Mark)
        .map(|i| i.id)
        .expect("a mark item");
    h.shell.set_lane(Lane::Marks);
    h.shell.select_item(Some(id));
    assert!(h.item(id).original.is_none());
    for chip in ["Registered, F2", "Original, F2"] {
        assert!(by_label(ui, chip).is_empty(), "{chip} is offered");
    }
    special(ui, Key::F2);
    assert!(rv.get_registered(), "F2 took the overlays away");
    one(ui, "Overlay, Space");
    special(ui, Key::DownArrow);
    assert!(rv.get_registered(), "the next item lost its overlays");
}

/// A mark item's text summary wraps in the frame: a no-break space (U+00A0) joins each option's
/// letter to its fill, so a line never ends on a letter whose fill starts the next.
#[test]
fn req_a11_real_backend_the_item_summary_keeps_each_letter_with_its_fill() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "item-summary",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    h.shell.navigate(Page::Review);
    h.shell.set_lane(Lane::Marks);
    let id = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Marks)
        .groups
        .iter()
        .flat_map(|g| &g.items)
        .find(|i| i.kind == ReviewKind::Mark)
        .map(|i| i.id)
        .expect("a mark item");
    h.shell.select_item(Some(id));
    settle();
    let summary = with_prefix(ui, "Item summary: ");
    assert_eq!(summary.len(), 1, "one text summary of the item");
    let text = &summary[0].0;
    for o in 0..synth::OPTIONS {
        let l = letter(o);
        assert!(
            text.contains(&format!("{l}\u{a0}0.")) || text.contains(&format!("{l}\u{a0}1.")),
            "{l} is not joined to its fill: {text:?}"
        );
        assert!(
            !text.contains(&format!("{l} 0.")) && !text.contains(&format!("{l} 1.")),
            "a line can end on {l} and start on its fill: {text:?}"
        );
    }
}

/// An unresolved identity in a real exam: its code help (F1) named the write-in boxes and the
/// seat map, which a real exam does not read, and D, which it refuses. The help names the
/// student number and the keys it records, and ends where every key is listed, written as the
/// system writes the shortcut; the Settings keymap offers the same keys.
#[test]
fn req_a11_real_backend_identity_help_and_keymap_name_what_a_real_exam_records() {
    use shell_slint::platform::{self, Modifier, Platform, ShortcutKey};
    use slint::platform::Key;
    use support::a11::special;
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 12,
        folder: "identity-help",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    let rv = ui.global::<ReviewVM>();
    h.shell.navigate(Page::Review);
    h.shell.set_lane(Lane::Identity);
    let id = h
        .app
        .borrow()
        .review_queue(&h.exam, Lane::Identity)
        .groups
        .iter()
        .find(|g| g.code == "IDN-004")
        .map(|g| g.items[0].id)
        .expect("an unresolved identity");
    h.shell.select_item(Some(id));
    special(ui, Key::F1);
    assert!(rv.get_help_open());
    let help = rv.get_help_text().to_string();
    for w in ["write-in", "seat map", "D = duplicate"] {
        assert!(!help.contains(w), "the help names {w:?}: {help}");
    }
    assert!(
        help.contains("student number") && help.contains("1–3") && help.contains("N = not on"),
        "{help}"
    );
    let settings = platform::shortcut(Platform::current(), &[Modifier::Ctrl], ShortcutKey::Comma);
    assert!(
        help.ends_with(&format!(" Every key is listed in Settings ({settings}).")),
        "{help}"
    );
    h.shell.set_platform(Platform::MacOs);
    assert!(
        rv.get_help_text()
            .ends_with(" Every key is listed in Settings (⌘,)."),
        "{}",
        rv.get_help_text()
    );
    h.shell.set_platform(Platform::current());
    // the keymap lists what an identity item takes
    h.shell.navigate(Page::Settings);
    assert!(by_label(ui, "Identity: candidate · N · D").is_empty());
    one(ui, "Identity: candidate · N");
    let texts = all_texts(ui);
    assert!(
        texts.iter().any(|t| t == "Not on roster")
            && !texts.iter().any(|t| t.contains("duplicate")),
        "{texts:?}"
    );
}

/// The texts of a real session name no crate, CLI flag, backticked identifier or engine
/// method: Results speaks of Setup's Replace key…, the Setup template card of its options in
/// words.
#[test]
fn req_a11_real_backend_texts_name_no_command_or_identifier() {
    const NAMES: [&str; 6] = [
        "`",
        "--",
        "omr-scoring",
        "erase_only",
        "fiducials",
        "DIGITS",
    ];
    let dir = tempfile::tempdir().expect("temp dir");
    let h = inferred_key_exam(dir.path());
    let ui = &h.ui;
    for p in [Page::Setup, Page::Scan, Page::Results] {
        h.shell.navigate(p);
        assert_never_shown(ui, &NAMES, &format!("{p:?}"));
    }
    let rs = ui.global::<ResultsVM>();
    assert!(
        rs.get_blackboard_note().contains("Replace key"),
        "{}",
        rs.get_blackboard_note()
    );
}

/// The release readiness of Results says each check in words: no line names a catalogue code
/// (three capitals, a hyphen and three digits), though the core's line of the probable mis-keys
/// to decide names theirs. That line counts the high-confidence ones and says so: the table may
/// flag a "Probable mis-key" of low confidence beside its 0. The Students tile adds up: one sheet's
/// student is not on the roster, and the caption counts those who are.
#[test]
fn req_a11_real_backend_readiness_names_no_catalogue_code() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    tab(ui, "Results").invoke_accessible_default_action();
    settle();
    let rs = ui.global::<ResultsVM>();
    assert_eq!(
        (
            rs.get_students().as_str(),
            rs.get_students_caption().as_str()
        ),
        ("60", "59 of 62 on roster · 3 absent")
    );
    let checks: Vec<String> = rs
        .get_readiness()
        .iter()
        .map(|c| c.text.to_string())
        .collect();
    assert!(
        checks.iter().any(|c| c.contains("high-confidence mis-key")),
        "{checks:?}"
    );
    for c in &checks {
        let code = c.as_bytes().windows(7).any(|w| {
            w[..3].iter().all(u8::is_ascii_uppercase)
                && w[3] == b'-'
                && w[4..].iter().all(u8::is_ascii_digit)
        });
        assert!(!code, "{c:?} names a code: {checks:?}");
    }
}

/// A click on a Scan tile opens the item of that sheet, not the first item of its code in the
/// queue (another student's, opened under the clicked sheet's name).
#[test]
fn req_a11_real_backend_a_tile_opens_its_own_sheet() {
    let dir = tempfile::tempdir().expect("temp dir");
    let spec = synth::Spec {
        sheets: 24,
        folder: "tiles",
        ..MIDTERM
    };
    let built = synth::build(&spec, dir.path());
    let h = harness(AppBackend::project(&built.project, "principal:a11").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    tab(ui, "Scan").invoke_accessible_default_action();
    // every tile with a code whose sheet is not the first of that code in the queue
    let tiles: Vec<(String, String, String)> = ui
        .global::<ScanVM>()
        .get_thumbs()
        .iter()
        .filter(|t| t.state == 1)
        .map(|t| {
            (
                t.label.to_string(),
                t.serial.to_string(),
                t.code.to_string(),
            )
        })
        .collect();
    assert!(tiles.len() >= 3, "{tiles:?}");
    let mut other_sheet = 0;
    for (label, serial, code) in tiles {
        let first = Lane::ALL.iter().find_map(|&l| {
            let q = h.app.borrow().review_queue(&h.exam, l);
            q.groups
                .iter()
                .find(|g| g.code == code)
                .and_then(|g| g.items.first())
                .map(|i| i.id)
        });
        let first_serial = first.map(|id| h.item(id).serial).unwrap_or_default();
        if first_serial != serial {
            other_sheet += 1;
        }
        h.shell.navigate(Page::Scan);
        click(ui, &one(ui, &label));
        assert_eq!(ui.global::<App>().get_page(), Page::Review, "{label}");
        let id = h.shell.current_item().expect("an item");
        let it = h.item(id);
        assert_eq!(it.serial, serial, "{label} opened booklet {}", it.serial);
        assert_eq!(it.code, code, "{label}");
    }
    assert!(other_sheet > 0, "a sheet that is not the first of its code");
}

/// A CLO with no evidence read 0 %: the core gives it no average, no share and no verdict, and
/// the window showed μ 0 % and π 0 % with "Insufficient evidence". Nor did a verdict say it was
/// provisional while answers wait in Review. The synthetic midterm with CLO1's questions (1 to 8)
/// unmapped: CLO1 reads μ –, π – and no CI, its pill "Not assessed" in the neutral tone; while
/// answers wait in Review, every other CLO's note and label say provisional, and the summary
/// counts the CLO not assessed and says why the verdicts are provisional; every item settled,
/// none is.
#[test]
fn req_a11_real_an_unassessed_clo_reads_no_figure_and_open_answers_keep_verdicts_provisional() {
    use shell_slint::ui::Tone;
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    for q in 1..=8 {
        h.app
            .borrow_mut()
            .set_mapping_weight(&h.exam, q, 0, None)
            .expect("CLO1's mapping cleared");
    }
    assert!(h.open_items() > 0, "answers wait in Review");
    let shown = || {
        h.shell.navigate(Page::Outcomes);
        let ov = ui.global::<OutcomesVM>();
        let rows: Vec<_> = ov.get_clos().iter().collect();
        (rows, ov.get_attained_summary().to_string())
    };
    let unassessed = |rows: &[shell_slint::ui::CloRow]| {
        let c = rows.iter().find(|c| c.code == "CLO1").expect("CLO1's row");
        assert_eq!(
            [
                &c.average_text,
                &c.proportion_text,
                &c.average_ci_text,
                &c.proportion_ci_text
            ]
            .map(|t| t.as_str()),
            ["μ –", "π –", "μ CI –", "π CI –"],
            "{}",
            c.label
        );
        for (meter, value) in [
            ("CLO1 average", "μ –"),
            ("CLO1 share at or above threshold", "π –"),
        ] {
            assert_eq!(one(ui, meter).accessible_value().as_deref(), Some(value));
        }
        assert_eq!(
            (c.verdict.as_str(), c.verdict_tone, c.note.as_str()),
            ("Not assessed", Tone::Neutral, "no items mapped")
        );
        assert!(
            c.label.contains(
                ", average – (95 % CI –), share at or above threshold – (95 % CI –), verdict on "
            ) && c.label.contains(": Not assessed, n "),
            "{}",
            c.label
        );
        one(ui, &c.label);
    };
    let (rows, summary) = shown();
    unassessed(&rows);
    for c in rows.iter().filter(|c| c.code != "CLO1") {
        assert!(c.note.ends_with(" · provisional"), "{}: {}", c.code, c.note);
        assert!(
            c.label.contains(&format!(": {}, provisional", c.verdict)),
            "{}",
            c.label
        );
    }
    assert!(
        summary.contains(" · 1 not assessed")
            && summary.ends_with(" · provisional while answers wait in Review"),
        "{summary}"
    );
    // every answer decided: nothing is provisional any more
    resolve_everything(&h);
    let (rows, summary) = shown();
    unassessed(&rows);
    for c in &rows {
        assert!(
            !c.note.contains("provisional") && !c.label.contains("provisional"),
            "{}: {}",
            c.code,
            c.label
        );
    }
    assert!(
        summary.contains(" · 1 not assessed") && !summary.contains("provisional"),
        "{summary}"
    );
}

/// The B.1 table's Actual levels end their figures with the core's " *", which the exported
/// sheet's footnote starts with, and the window's footnote under the table did not: the asterisk
/// pointed to nothing on the screen. Where a cell carries one, the footnote starts with "* ".
#[test]
fn req_a11_real_the_b1_footnote_starts_with_the_asterisk_of_its_cells() {
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    ui.window()
        .set_size(slint::LogicalSize::new(1600.0, 1100.0));
    h.shell.navigate(Page::Outcomes);
    let marked = all_texts(ui).iter().filter(|t| t.contains("% *")).count();
    assert!(marked > 0, "a B.1 Actual level marks its figures with *");
    let foot = ui.global::<OutcomesVM>().get_footnote().to_string();
    assert!(foot.starts_with("* "), "{foot}");
}

/// Results' grade distribution runs from A+ to F, as the demo's does: on a real exam the chart
/// ran from F to A+, the order the core lists its scale in, and its table view with it. The
/// chart's A+ stands left of its F, and the table lists A+ above F.
#[test]
fn req_a11_real_the_grade_distribution_runs_from_a_plus_to_f() {
    use i_slint_backend_testing::ElementHandle;
    let dir = tempfile::tempdir().expect("temp dir");
    let built = synth::build(&MIDTERM, dir.path());
    let h = harness(AppBackend::project(&built.exam_dir, "principal:a11").expect("open"));
    let ui = &h.ui;
    click(ui, &tab(ui, "Results"));
    settle();
    let chart = one(
        ui,
        "Grade distribution chart; the table view lists the same counts",
    );
    let texts = chart.query_descendants().match_inherits("Text").find_all();
    let x = |letter: &str| {
        texts
            .iter()
            .find(|t| t.accessible_label().as_deref() == Some(letter))
            .unwrap_or_else(|| panic!("the chart's letter {letter}"))
            .absolute_position()
            .x
    };
    assert!(
        x("A+") < x("F"),
        "the grade chart runs from A+ to F: A+ at x {}, F at x {}",
        x("A+"),
        x("F")
    );
    // the table view lists the bands in the same order, top to bottom ("A+  أ+")
    click(ui, &one(ui, "Grade table view"));
    settle();
    let table = ElementHandle::find_by_element_type_name(ui, "GradeTable")
        .next()
        .expect("the grade table");
    let cells = table.query_descendants().match_inherits("Text").find_all();
    let y = |letter: &str| {
        cells
            .iter()
            .find(|t| {
                t.accessible_label()
                    .is_some_and(|l| l.starts_with(&format!("{letter} ")))
            })
            .unwrap_or_else(|| panic!("the table's row of {letter}"))
            .absolute_position()
            .y
    };
    assert!(
        y("A+") < y("F"),
        "the grade table lists A+ first: A+ at y {}, F at y {}",
        y("A+"),
        y("F")
    );
    // the Arabic grade is a run of its own, so its plus stands on its left, as the chart draws it
    let first = cells
        .iter()
        .filter_map(|t| t.accessible_label())
        .find(|l| l.starts_with("A+ "));
    assert_eq!(first.as_deref(), Some("A+  \u{2068}أ+\u{2069}"));
}
