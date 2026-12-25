//! A later batch appended to a graded exam (a second section scanned on another day, §8.1,
//! §13.4): the exam is graded again over every original (the stored ones and the new files),
//! so batch statistics, collation, serials and the queue are exactly those of grading
//! everything at once; the key in force and every human resolution carry over by stable key
//! (booklet = its first page, question, code), and a re-run that contradicts a human value
//! raises SYS-032 (`rerun_disagrees_with_override`) instead of overwriting it.

use crate::AppError;
use crate::ingest::SourceFile;
use crate::model::{Booklet, EffectiveKey, FormSource, ResponseStatus, Session};
use crate::review::{ItemKind, ItemState, ReviewItem};
use crate::store::StoreWriter;
use omr_model::exceptions::Target;
use omr_model::{Exception, Scope, Severity};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
/// inferred key is inferred again over every booklet, as a new version when it changed (`next` at
/// least, the number after those the store holds).
pub(crate) fn carry_key(prior: &Session, key: &mut Option<EffectiveKey>, next: u32) {
    match (&prior.key, key.as_mut()) {
        (Some(old), _) if !old.inferred => *key = Some(old.clone()),
        (Some(old), Some(new)) if new.inferred => {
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

/// SYS-032 (ERROR): a re-run disagrees with a human resolution, which is kept (§13.4).
fn sys032(scope: Scope, serial: u32, question: Option<u16>, detail: String) -> Exception {
    Exception::must("SYS-032", Severity::Error, scope)
        .with_sub_reason("rerun_disagrees_with_override")
        .with_target(Target {
            booklet: Some(serial),
            question,
            ..Target::default()
        })
        .with_detail(detail)
}

/// The re-run's booklet of every page ID: a page's own booklet, or for a copy the re-run
/// superseded as a rescan (COL-003, e.g. a cleaner scan of the sheet in the new batch) the
/// booklet of the copy graded instead.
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
                let e = p.refusal.as_ref().filter(|e| e.code == "COL-003")?;
                by_serial.get(&e.target.booklet?).copied()
            })?;
            Some((p.page_id.clone(), bi))
        })
        .collect()
}

/// Before the queue is built: human values the re-run contradicts are kept and flagged
/// (SYS-032), so they are queued instead of silently replaced. A booklet is found by its first
/// page, also when that page is now a superseded rescan.
pub(crate) fn mark_conflicts(prior: &Session, session: &mut Session) -> usize {
    let by_page = booklet_by_page(session);
    let mut conflicts = 0;
    for ob in &prior.booklets {
        let Some(&bi) = by_page.get(&first_page(prior, ob)) else {
            continue;
        };
        let b = &mut session.booklets[bi];
        for (q, oq) in ob.questions.iter().enumerate() {
            let Some(nq) = b.questions.get_mut(q) else {
                continue;
            };
            if matches!(
                oq.status,
                ResponseStatus::Confirmed | ResponseStatus::Changed
            ) && nq.status == ResponseStatus::Auto
                && nq.current != oq.current
            {
                nq.recognized.exceptions.push(sys032(
                    Scope::Item,
                    b.serial,
                    Some(q as u16),
                    "the re-run reads this answer differently from a reviewer's decision; the \
                     reviewer's answer is kept until someone confirms either"
                        .into(),
                ));
                nq.current = oq.current.clone();
                nq.status = ResponseStatus::Pending;
                conflicts += 1;
            }
        }
        let auto_identity = !b
            .identity
            .exceptions
            .iter()
            .any(|e| e.severity >= Severity::Error);
        if ob.identity.confirmed && auto_identity && b.identity.student != ob.identity.student {
            b.identity.exceptions.push(sys032(
                Scope::Booklet,
                b.serial,
                None,
                "the re-run assigns this booklet to another student than a reviewer did; the \
                 reviewer's choice is kept until someone confirms either"
                    .into(),
            ));
            b.identity.student = ob.identity.student.clone();
            conflicts += 1;
        }
        // A reviewer's form stands (the engine's choice of a declared form never overrides).
        if ob.form_source == FormSource::Reviewed && b.form != ob.form {
            let has_item = b
                .exceptions
                .iter()
                .any(|e| e.code == "IDN-003" || e.code == "SCO-005");
            if !has_item {
                b.form = ob.form;
                b.form_source = FormSource::Reviewed;
            }
        }
    }
    conflicts
}

/// The stable key of a review item: kind, code, sub-reason, question and subject (a
/// booklet's first page, a page, or the exam).
fn item_key(s: &Session, it: &ReviewItem) -> (String, String, String, Option<u16>, String) {
    let subject = match (it.kind, it.booklet, it.page) {
        (ItemKind::Notice, _, Some(p)) => s.pages[p].page_id.clone(),
        (_, Some(b), _) => format!("booklet:{}", first_page(s, &s.booklets[b])),
        (_, None, Some(p)) => s.pages[p].page_id.clone(),
        _ => String::new(),
    };
    (
        format!("{:?}", it.kind),
        it.code.clone(),
        it.sub_reason.clone().unwrap_or_default(),
        it.question,
        subject,
    )
}

/// After the queue is built: every item the earlier run had deferred, escalated, sent to
/// rescan or resolved gets that state again, and a resolution's booklet data (answer,
/// student, form, released hold) is applied. Returns the carried resolutions and the map of
/// old → new item IDs.
pub(crate) fn carry_review(prior: &Session, session: &mut Session) -> (usize, BTreeMap<u64, u64>) {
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
        ids.insert(o.id, session.review.items[k].id);
        if o.state == ItemState::Open {
            continue;
        }
        let it = &mut session.review.items[k];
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
