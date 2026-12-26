//! A later batch appended to a graded exam (a second section scanned on another day, §8.1,
//! §13.4): the exam is graded again over every original (the stored ones and the new files),
//! so batch statistics, collation, serials and the queue are exactly those of grading
//! everything at once; the key in force and every human resolution carry over by stable key (a
//! mark by its page and question, a booklet by its first page). A human value is never overwritten
//! and never lost: when the re-run reads otherwise, or grades another scan of the page and is not
//! sure of it, the value is kept and asked about (SYS-032 `rerun_disagrees_with_override`) in
//! every later run until someone answers. A student given by hand who turns up on another sheet
//! too is asked about on both (SYS-032 and IDN-005): one student never counts twice unasked.

use crate::ingest::SourceFile;
use crate::model::{
    Booklet, EffectiveKey, FormSource, IdentityState, PageState, ResponseStatus, Session,
};
use crate::review::{Decision, ItemKind, ItemState, ReviewItem, suggestion_of};
use crate::store::StoreWriter;
use crate::{AppError, ExamDefinition};
use omr_identity::IdentityStatus;
use omr_model::exceptions::Target;
use omr_model::{Exception, Scope, Severity};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The sub-reason of a SYS-032 raised here.
const DISAGREES: &str = "rerun_disagrees_with_override";

/// What an appended batch did.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AppendReport {
    /// The new scan batch, e.g. `batch-2`.
    pub batch: String,
    /// Input files read for this batch.
    pub files: usize,
    /// Pages the batch added (new originals).
    pub new_pages: usize,
    /// Pages of this batch that were byte-identical to an ingested file (CAP-011).
    pub duplicates: usize,
    /// Booklets before and after.
    pub booklets_before: usize,
    /// Booklets after the batch.
    pub booklets_after: usize,
    /// Review resolutions carried over from the earlier run.
    pub carried_over: usize,
    /// Human values the re-run contradicts (SYS-032, queued).
    pub conflicts: usize,
}

/// What a roster given to a graded exam did ([`crate::ExamProject::set_roster`],
/// [`crate::ExamProject::set_roster_file`]).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RosterReport {
    /// Students on the roster.
    pub students: usize,
    /// Booklets matched to a roster student.
    pub matched: usize,
    /// Booklets matched to no roster student (not on it, or a number too unclear to match):
    /// each is an identity item.
    pub not_on_roster: usize,
    /// Roster students who handed in no sheet (provisional while an identity item is open).
    pub absent: usize,
    /// Review resolutions carried over from the earlier run.
    pub carried_over: usize,
    /// Human values the re-run contradicts (SYS-032, queued).
    pub conflicts: usize,
    /// The roster import's notes (repairs, scheme mismatches), student numbers masked.
    pub warnings: Vec<String>,
}

/// An input file read for grading, or the path of an unreadable one and why.
pub type SourceRead = Result<SourceFile, (PathBuf, String)>;

/// The originals of an exam, read back from the project store (verified), as the sources of
/// a re-run, in the exam's order. Unreadable inputs, which have no stored original, come back as
/// the same refusal, under the stored name and said as a file that cannot be read is said now
/// ([`source_name`]); by their place and that name the re-run gives their pages the IDs they were
/// stored with ([`crate::pipeline::grade_into`]).
pub fn stored_sources(session: &Session, store: &StoreWriter) -> Result<Vec<SourceRead>, AppError> {
    let by_sha: BTreeMap<&str, &str> = session
        .sources
        .iter()
        .filter_map(|s| s.blake3.as_deref().map(|b| (s.sha384.as_str(), b)))
        .collect();
    let mut out = Vec::with_capacity(session.sources.len());
    for s in &session.sources {
        match by_sha.get(s.sha384.as_str()) {
            Some(b3) => {
                let bytes = store.read_object(b3, &s.sha384)?;
                let f = SourceFile::from_bytes(Path::new(&s.name), bytes).ok_or_else(|| {
                    AppError::Internal(format!("{}: stored original of unknown type", s.name))
                })?;
                out.push(Ok(f));
            }
            None => {
                let (name, why) = source_name(&s.name);
                let why = why.unwrap_or_else(|| "file could not be read".into());
                out.push(Err((PathBuf::from(name), why)));
            }
        }
    }
    Ok(out)
}

/// The name of an exam's source file as the exam keeps it, read back: the file's name and, for a
/// file that could not be read (`name (unreadable: why)`), why, said as it is said now
/// ([`reason_now`]). Only the bracket that closes `(unreadable: …)` is taken off: a reason keeps
/// its own.
pub(crate) fn source_name(kept: &str) -> (&str, Option<String>) {
    match kept.split_once(" (unreadable: ") {
        Some((name, why)) => (name, Some(reason_now(why.strip_suffix(')').unwrap_or(why)))),
        None => (kept, None),
    }
}

/// The name of an exam's source file as the exam keeps it, shown: as kept, with why a file could
/// not be read said as it is said now ([`source_name`]).
pub(crate) fn shown_source_name(kept: &str) -> String {
    match source_name(kept) {
        (name, Some(why)) => format!("{name} (unreadable: {why})"),
        (name, None) => name.to_string(),
    }
}

/// Why a file could not be read, as an exam keeps it, said as it is said now. An earlier version
/// kept a file error in the system's words with the error's number ("Access is denied. (os
/// error 5)"; once it graded the exam again, with the number's closing bracket cut): that is
/// said as [`crate::export::io_words`] says the error, when this system says that number in
/// those words, else in those words without the number and the full stop (an exam graded on
/// another system, or in another language). Any other reason is said as kept.
fn reason_now(why: &str) -> String {
    let Some((words, number)) = why.rsplit_once(" (os error ") else {
        return why.to_string();
    };
    let number = number.strip_suffix(')').unwrap_or(number);
    let Ok(code) = number.parse::<i32>() else {
        return why.to_string();
    };
    let e = std::io::Error::from_raw_os_error(code);
    if e.to_string() == format!("{words} (os error {code})") {
        crate::export::io_words(&e)
    } else {
        words.trim_end_matches('.').to_string()
    }
}

/// The key of the re-run: a supplied (or corrected) key stays in force with its version; an
/// inferred key is inferred again over every booklet, but for what the instructor confirmed or
/// changed in it, as a new version when it changed (`next` at least, the number after those the
/// store holds).
pub(crate) fn carry_key(prior: &Session, key: &mut Option<EffectiveKey>, next: u32) {
    match (&prior.key, key.as_mut()) {
        (Some(old), _) if !old.inferred => *key = Some(old.clone()),
        (Some(old), Some(new)) => {
            for c in &prior.key_sheets.confirmed {
                new.forms[c.form].clone_from(&old.forms[c.form]);
            }
            for d in crate::keysheet::changes(prior) {
                new.forms[d.form][d.question].clone_from(&old.forms[d.form][d.question]);
            }
            new.version = if new.forms == old.forms
                && new.points == old.points
                && new.form_points == old.form_points
            {
                old.version
            } else {
                next.max(old.version + 1)
            };
        }
        _ => {}
    }
}

fn first_page(s: &Session, b: &Booklet) -> String {
    b.pages
        .first()
        .map(|&p| s.pages[p].page_id.clone())
        .unwrap_or_default()
}

/// The student number bubbled on a booklet, `_` for an empty column. `identity.read` masks one
/// that could be a national ID.
fn number_on(s: &Session, b: &Booklet) -> String {
    let bubbled = |&p: &usize| Some(s.pages[p].read.as_ref()?.student_id.as_ref()?.text());
    b.pages.iter().find_map(bubbled).unwrap_or_default()
}

/// SYS-032 (ERROR): a re-run disagrees with a human resolution, which is kept (§13.4).
fn sys032(scope: Scope, serial: u32, question: Option<u16>, detail: String) -> Exception {
    Exception::must("SYS-032", Severity::Error, scope)
        .with_sub_reason(DISAGREES)
        .with_target(Target {
            booklet: Some(serial),
            question,
            ..Target::default()
        })
        .with_detail(detail)
}

/// The re-run's booklet of every page ID: a page's own booklet, or for a copy that is not graded
/// the booklet of the copy graded instead: one superseded as a rescan (COL-003, e.g. by a cleaner
/// scan of the sheet in the new batch), or held out because the marks differ (COL-004). A sheet of
/// another version with the same number is no copy.
fn booklet_by_page(s: &Session) -> BTreeMap<String, usize> {
    let by_serial: BTreeMap<u32, usize> = s
        .booklets
        .iter()
        .enumerate()
        .map(|(i, b)| (b.serial, i))
        .collect();
    s.pages
        .iter()
        .filter_map(|p| {
            let bi = p.booklet.or_else(|| {
                let copy = |e: &&Exception| {
                    e.code == "COL-003" || e.sub_reason.as_deref() == Some("marks_differ")
                };
                let held_out = p.read.iter().flat_map(|r| &r.exceptions);
                let e = p.refusal.iter().chain(held_out).find(copy)?;
                by_serial.get(&e.target.booklet?).copied()
            })?;
            Some((p.page_id.clone(), bi))
        })
        .collect()
}

fn raised(ex: &[Exception], code: &str) -> bool {
    ex.iter().any(|e| e.code == code)
}

/// A reviewer's student: decided, or kept by an earlier re-run and not answered since.
fn reviewed(id: &IdentityState) -> bool {
    id.confirmed || raised(&id.exceptions, "SYS-032")
}

/// Puts the student of a booklet to a reviewer.
fn ask_identity(b: &mut Booklet, e: Exception) {
    b.identity.exceptions.push(e);
    b.identity.status = IdentityStatus::Review;
}

/// Keeps the student a reviewer gave a booklet, or nobody, and asks about it (SYS-032); a kept
/// student is the first of the candidates to choose from. One who is not on the roster cannot be
/// chosen, and the question says so.
fn keep_student(
    def: &ExamDefinition,
    b: &mut Booklet,
    student: Option<String>,
    mut detail: String,
) {
    let id = &mut b.identity;
    if let Some(kept) = student.as_ref().filter(|s| def.on_roster(s)) {
        let at = id.candidates.iter().position(|c| c.0 == *kept);
        let first = at.map_or((kept.clone(), 0.0), |i| id.candidates.remove(i));
        id.candidates.insert(0, first);
    } else if student.is_some() {
        detail = "the student a reviewer gave this booklet is not on the roster; decide whose it \
                  is"
        .into();
    }
    id.student = student;
    ask_identity(b, sys032(Scope::Booklet, b.serial, None, detail));
}

/// Before the queue is built: human values that no longer stand unasked (see the module) are kept
/// and flagged (SYS-032), so they are queued instead of replaced. A booklet is found by its first
/// page, also when another copy of that page is graded now. When the student a reviewer gave one
/// booklet turns up on another (the student's own sheet, or a sheet scanned again), both are asked
/// about. Returns what is asked for a new reason, by booklet and question (none: the student):
/// another scan has the student now, two scans that are one sheet now were decided otherwise, or
/// the roster has changed since: it no longer has the student decided, or one has joined it, and
/// the booklet was nobody's, carries that student's number, or could be theirs while the student
/// decided was on it before. No earlier answer settles that ([`carry_review`]).
pub(crate) fn mark_conflicts(
    prior: &Session,
    session: &mut Session,
) -> BTreeSet<(usize, Option<u16>)> {
    let by_page = booklet_by_page(session);
    let place = |b: &Booklet| by_page.get(&first_page(prior, b)).copied();
    // What was asked and answered about a booklet stands while the same scan of it is graded, and
    // so does that it is nobody's while that is asked about again.
    let same_scan = |b: &Booklet| {
        place(b).filter(|&i| first_page(session, &session.booklets[i]) == first_page(prior, b))
    };
    let stands = |id: &IdentityState| id.confirmed || reviewed(id) && id.student.is_none();
    let answered: BTreeSet<usize> = (prior.booklets.iter())
        .filter(|b| stands(&b.identity))
        .filter_map(same_scan)
        .collect();
    // The booklets the run before asked about, each with the students it was about: the one it
    // was to have, and the one whose number it carries.
    let had = |code: &str| -> BTreeSet<(usize, &str)> {
        (prior.review.items.iter())
            .filter(|it| it.kind == ItemKind::Identity)
            .filter_map(|it| {
                let b = &prior.booklets[it.booklet?];
                let i = same_scan(b).filter(|_| raised(&b.identity.exceptions, code))?;
                let to_have = match &it.suggestion {
                    Some(Decision::Student(s)) => s.as_str(),
                    _ => "",
                };
                Some([(i, to_have), (i, b.identity.read.as_str())])
            })
            .flatten()
            .collect()
    };
    let (asked, kept) = (had("IDN-005"), had("SYS-032"));
    let given: BTreeSet<(usize, &str)> = (prior.booklets.iter())
        .filter(|b| reviewed(&b.identity))
        .filter_map(|b| Some((place(b)?, b.identity.student.as_deref()?)))
        .collect();
    let mut fresh = BTreeSet::new();
    let roster = |s: &Session| -> BTreeSet<String> {
        let rows = s.definition.roster.iter().flatten();
        rows.map(|r| omr_identity::normalize_id(&r.id)).collect()
    };
    let joined = &roster(session) - &roster(prior);
    let mut whose = BTreeMap::new();
    for b in prior.booklets.iter().filter(|b| reviewed(&b.identity)) {
        let Some(bi) = place(b) else {
            continue;
        };
        let student = &b.identity.student;
        let id = &session.booklets[bi].identity;
        let roster_differs = match student {
            None => !joined.is_empty(),
            Some(s) => {
                let number = number_on(session, &session.booklets[bi]);
                // Everyone the run gives a chance. It lists five: when all of them have one, there
                // may be more. A sheet without a digit could be anyone's, which says nothing.
                let could_be: Vec<&String> = (id.candidates.iter())
                    .filter(|c| c.1 > 1e-3)
                    .map(|c| &c.0)
                    .collect();
                let says = number.bytes().any(|d| d.is_ascii_digit()) && !joined.contains(s);
                let finds = |o| says && (could_be.len() == 5 || could_be.contains(&o));
                let mut others = joined.iter().filter(|o| *o != s);
                !session.definition.on_roster(s) || others.any(|o| *o == number || finds(o))
            }
        };
        if roster_differs || *whose.entry(bi).or_insert(student) != student {
            fresh.insert((bi, None));
        }
    }
    for this in &given {
        let (bi, student) = *this;
        let label = session.booklets[bi].label();
        let mut found = Vec::new();
        for (i, b) in session.booklets.iter_mut().enumerate() {
            let other = &(i, student);
            let shared = raised(&b.identity.exceptions, "IDN-005");
            // A question of the run before is put as it was, in the turn of the booklet that was
            // to keep its student, so that its answers carry over. Two booklets asked about for
            // their one number, of which the reviewer has settled this one, are no question.
            let same = kept.contains(this) && asked.contains(other);
            let turned = asked.contains(this) && kept.contains(other);
            let settled = asked.contains(this) && asked.contains(other) && shared;
            let reads = b.identity.student.as_deref() == Some(student);
            let holds = given.contains(other) || reads && (same || !answered.contains(&i));
            if i == bi || !holds || !same && (turned || settled) {
                continue;
            }
            found.push(b.label());
            if !same {
                fresh.insert((bi, None));
            }
            if !shared {
                let e = Exception::must("IDN-005", Severity::Error, Scope::Student)
                    .with_target(Target {
                        booklet: Some(b.serial),
                        ..Target::default()
                    })
                    .with_detail(format!(
                        "a reviewer gave this student to {label} too; decide which of the two is \
                         the student's"
                    ));
                ask_identity(b, e);
            }
        }
        if !found.is_empty() {
            let b = &mut session.booklets[bi];
            let detail = format!(
                "the student a reviewer gave this booklet is on {} too; the reviewer's choice is \
                 kept until someone decides which of them is the student's",
                found.join(" and ")
            );
            keep_student(&session.definition, b, Some(student.into()), detail);
        }
    }
    let labels = session.definition.option_labels();
    let mut decided = BTreeMap::new();
    for (obi, ob) in prior.booklets.iter().enumerate() {
        let Some(&bi) = by_page.get(&first_page(prior, ob)) else {
            continue;
        };
        // An answer given in the run before settles every doubt about the scan it was given on.
        let settled = |kind: ItemKind, question: Option<u16>| {
            prior.review.items.iter().any(|it| {
                it.kind == kind
                    && it.booklet == Some(obi)
                    && it.question == question
                    && it.state == ItemState::Resolved
            })
        };
        let same_copy = first_page(session, &session.booklets[bi]) == first_page(prior, ob);
        let b = &mut session.booklets[bi];
        for (q, oq) in ob.questions.iter().enumerate() {
            let Some(nq) = b.questions.get_mut(q) else {
                continue;
            };
            let answered = matches!(
                oq.status,
                ResponseStatus::Confirmed | ResponseStatus::Changed
            );
            if !answered && !raised(&oq.recognized.exceptions, "SYS-032") {
                continue;
            }
            let same_page = session.pages[nq.page].page_id == prior.pages[oq.page].page_id;
            if *decided.entry((bi, q)).or_insert(&oq.current) != &oq.current {
                fresh.insert((bi, Some(q as u16)));
            }
            let certain = nq.recognized.auto_accepted;
            if certain && nq.recognized.response == oq.current {
                // Read as decided: it stays a reviewer's answer for the runs to come.
                if nq.status == ResponseStatus::Auto {
                    nq.status = ResponseStatus::Confirmed;
                }
            } else if certain || !same_page || !settled(ItemKind::Mark, Some(q as u16)) {
                let read = suggestion_of(&nq.recognized.response)
                    .map(|d| d.text(&labels, &session.definition.forms));
                let reads = match read {
                    // A mark on an option the exam does not use (MRK-017) is read for certain.
                    Some(r) if certain || raised(&nq.recognized.exceptions, "MRK-017") => r,
                    Some(r) => format!("{r}, but not for certain"),
                    None => "nothing for certain".into(),
                };
                let detail = format!(
                    "the re-run reads {reads}; the reviewer's answer is kept until someone \
                     confirms either"
                );
                nq.recognized.exceptions.push(sys032(
                    Scope::Item,
                    b.serial,
                    Some(q as u16),
                    detail,
                ));
                nq.current = oq.current.clone();
                nq.status = ResponseStatus::Pending;
            }
        }
        let id = &mut b.identity;
        // Of two scans that are one sheet now, the student given to either comes before nobody.
        let moot = ob.identity.student.is_none() && given.iter().any(|g| g.0 == bi);
        if reviewed(&ob.identity) && !moot && !raised(&id.exceptions, "SYS-032") {
            let doubt = id.exceptions.iter().any(|e| e.severity >= Severity::Error);
            let same = id.student == ob.identity.student;
            if !doubt && same {
                id.confirmed = true;
            } else if !doubt
                || !same_copy
                || fresh.contains(&(bi, None))
                || !settled(ItemKind::Identity, None)
            {
                let twins = id.exceptions.iter().find(|e| e.code == "IDN-005");
                let why = match twins {
                    _ if !same && ob.identity.student.is_none() => {
                        "gives this booklet a student, and a reviewer gave it none".into()
                    }
                    _ if !same => "does not give this booklet the student a reviewer did".into(),
                    Some(e) => format!("asks whose this booklet is ({})", e.detail),
                    None => "is not sure whose this booklet is".into(),
                };
                let detail = format!(
                    "the re-run {why}; the reviewer's choice is kept until someone confirms either"
                );
                keep_student(&session.definition, b, ob.identity.student.clone(), detail);
            }
        }
        // A reviewer's form stands (the engine's choice of a declared form never overrides).
        if ob.form_source == FormSource::Reviewed {
            b.form = ob.form;
            b.form_source = FormSource::Reviewed;
        }
    }
    fresh
}

/// The stable key of a review item: kind, question and subject (a mark's page, a booklet's first
/// page, the blank pages of a blank booklet, a page, or the exam), with the code and sub-reason of
/// a notice or a form question. A mark or a student has one question at a time, and its answer
/// stands whatever the next run calls the doubt.
fn item_key(s: &Session, it: &ReviewItem) -> (String, String, String, Option<u16>, String) {
    let blank = |p: &&PageState| {
        let read = p.read.as_ref();
        read.is_some_and(|r| raised(&r.exceptions, "MRK-015"))
    };
    let subject = match (it.kind, it.booklet, it.page) {
        (ItemKind::Notice, Some(b), _) if it.code == "MRK-015" => {
            let pages = s.booklets[b].pages.iter().map(|&p| &s.pages[p]);
            let ids: Vec<_> = pages.filter(blank).map(|p| p.page_id.as_str()).collect();
            ids.join(" ")
        }
        (ItemKind::Notice | ItemKind::Mark, _, Some(p)) => s.pages[p].page_id.clone(),
        (_, Some(b), _) => format!("booklet:{}", first_page(s, &s.booklets[b])),
        (_, None, Some(p)) => s.pages[p].page_id.clone(),
        _ => String::new(),
    };
    let (code, sub_reason) = match it.kind {
        ItemKind::Mark | ItemKind::Identity => Default::default(),
        _ => (it.code.clone(), it.sub_reason.clone().unwrap_or_default()),
    };
    (
        format!("{:?}", it.kind),
        code,
        sub_reason,
        it.question,
        subject,
    )
}

/// After the queue is built: every item the earlier run had deferred, escalated, sent to
/// rescan or resolved gets that state again, and a resolution's booklet data (answer,
/// student, form, released hold) is applied. An answer or a student in `fresh`
/// ([`mark_conflicts`]) is a new question, which no earlier answer settles. Returns the carried
/// resolutions and the map of old → new item IDs.
pub(crate) fn carry_review(
    prior: &Session,
    session: &mut Session,
    fresh: &BTreeSet<(usize, Option<u16>)>,
) -> (usize, BTreeMap<u64, u64>) {
    let old: BTreeMap<_, &ReviewItem> = prior
        .review
        .items
        .iter()
        .map(|it| (item_key(prior, it), it))
        .collect();
    let new_keys: Vec<_> = session
        .review
        .items
        .iter()
        .map(|it| item_key(session, it))
        .collect();
    let mut ids = BTreeMap::new();
    let mut carried = 0;
    for (k, key) in new_keys.into_iter().enumerate() {
        let Some(o) = old.get(&key) else {
            continue;
        };
        let it = &mut session.review.items[k];
        ids.insert(o.id, it.id);
        // Only the answer to a decision asked again (SYS-032) settles that question; it settles
        // the doubt the decision was about too.
        let new = it.code == "SYS-032" && o.code != "SYS-032"
            || matches!(it.kind, ItemKind::Identity | ItemKind::Mark)
                && it
                    .booklet
                    .is_some_and(|b| fresh.contains(&(b, it.question)));
        if o.state == ItemState::Open || new && o.state == ItemState::Resolved {
            continue;
        }
        it.state = o.state;
        it.resolution = o.resolution.clone();
        it.deferrals = o.deferrals;
        if o.state != ItemState::Resolved {
            continue;
        }
        carried += 1;
        let (Some(ob), Some(bi)) = (o.booklet.map(|b| &prior.booklets[b]), it.booklet) else {
            continue;
        };
        let (kind, q, code) = (it.kind, it.question, it.code.clone());
        let b = &mut session.booklets[bi];
        match kind {
            ItemKind::Mark => {
                let q = usize::from(q.unwrap_or(0));
                if let (Some(nq), Some(oq)) = (b.questions.get_mut(q), ob.questions.get(q)) {
                    nq.current = oq.current.clone();
                    nq.status = oq.status;
                }
            }
            ItemKind::Identity => {
                b.identity.student = ob.identity.student.clone();
                b.identity.confirmed = ob.identity.confirmed;
            }
            ItemKind::Form => {
                it.suggestion = o.suggestion.clone();
                b.form = ob.form;
                b.form_source = ob.form_source;
            }
            ItemKind::Notice => {
                if b.hold.as_deref() == Some(code.as_str()) && ob.hold.is_none() {
                    b.hold = None;
                }
            }
        }
    }
    // Probable mis-keys (SCO-001, §12.2) are judged on the score run, not built with the
    // queue: each one carries over with its state and decision (a key kept with a note stays
    // kept), and the next judgement of the flags re-opens, withdraws or adds as the re-run's
    // item analysis says.
    for o in prior
        .review
        .items
        .iter()
        .filter(|i| i.code == "SCO-001" && i.flag.is_some())
    {
        let mut it = o.clone();
        it.id = session.review.items.len() as u64 + 1;
        ids.insert(o.id, it.id);
        if it.state == ItemState::Resolved && it.resolution.is_some() {
            carried += 1;
        }
        session.review.items.push(it);
    }
    // Parallel-run differences (MRK-001 `parallel_run_disagreement`, §23.7) are queued from a
    // comparison, not built with the queue: an open one stays open (its answer waits for review
    // again) while the re-run reads the answer as before; a decided one carries over as its
    // record (the decided answer itself carries over, or is SYS-032, above).
    let by_page = booklet_by_page(session);
    let labels = session.definition.option_labels();
    for o in prior.review.items.iter().filter(|i| {
        i.code == "MRK-001" && i.sub_reason.as_deref() == Some(crate::parallel::PARALLEL_SUB)
    }) {
        let (Some(ob), Some(q)) = (o.booklet.map(|b| &prior.booklets[b]), o.question) else {
            continue;
        };
        let Some(&bi) = by_page.get(&first_page(prior, ob)) else {
            continue;
        };
        let qi = usize::from(q);
        let (Some(oq), Some(nq)) = (ob.questions.get(qi), session.booklets[bi].questions.get(qi))
        else {
            continue;
        };
        let taken =
            session.review.items.iter().any(|i| {
                i.kind == ItemKind::Mark && i.booklet == Some(bi) && i.question == Some(q)
            });
        if taken {
            continue;
        }
        if o.is_open() && !(nq.status == ResponseStatus::Auto && nq.current == oq.current) {
            continue;
        }
        let e = Exception::must("MRK-001", Severity::Error, Scope::Item)
            .with_sub_reason(crate::parallel::PARALLEL_SUB)
            .with_detail(o.detail.clone());
        let mut it = crate::review::mark_item(session, bi, qi, &e, &labels);
        it.id = session.review.items.len() as u64 + 1;
        it.suggestion = o.suggestion.clone();
        it.incumbent = o.incumbent.clone();
        it.state = o.state;
        it.resolution = o.resolution.clone();
        it.deferrals = o.deferrals;
        ids.insert(o.id, it.id);
        if o.is_open() {
            session.booklets[bi].questions[qi].status = ResponseStatus::Pending;
        } else if it.resolution.is_some() {
            carried += 1;
        }
        session.review.items.push(it);
    }
    (carried, ids)
}
