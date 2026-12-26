# omr-cli

The `omr` binary (spec §4.3, §16.4): a headless front end over `omr-app` for own-form sheets,
grading, review and benchmarks.

```sh
export CARGO_TARGET_DIR=$PWD/target-app
cargo run --release -p omr-cli -- --help
```

## Commands

| Command | What |
|---|---|
| `omr templates [--example-spec]` | Lists the legacy templates (`iau-ccsit-v1`) and how to use generated sheets; `--example-spec` prints a starting own-form spec (JSON) |
| `omr sheet render --spec spec.json --out sheets.pdf [--copies N] [--key-out FILE] [--new-key]` | Printable PDF of every form × N copies (N from 1 to 10000). Every sheet has a serial of its own (form A from 1, form B from 10001, …), and the same one when more copies or another form are rendered later; then print only the added ones, the last of each form. The spec is `{"template": TemplateSpec, "exam_key_hex": "…"}`. A bare spec gets a fresh exam UUID and a new 32-byte page-code key, written owner-only to `--key-out` or to the private key folder (`<key dir>/exam-keys/<exam>.json`), never beside the PDF that goes to the print shop; grade with `--spec` that file. An existing key file is refused (exit 3) unless `--new-key` (sheets printed with the old key then become foreign). The key file is written once the sheets are made, just before the PDF: a render that fails leaves no new key file, and a key file `--new-key` was to replace as it was (one that cannot be put back is named on stderr). `--new-key` replaces that file in one step, never taking it away first (the new key is written beside it, then takes its place), so a new key that cannot be written leaves the old one in place |
| `omr grade <files/folders…> (--template NAME \| --spec spec.json) --questions N --out DIR` | The whole pipeline. Options: `--key key.csv` or `--infer-key`, `--key-sheet FILE` (repeatable: a teacher-filled key sheet, §10.1; with key sheets the run is held, nothing scored, until `omr key confirm`; key sheets inside the scans are found by the marker rule, `--key-sheet-marker 0,9\|none`), `--roster roster.csv\|.xlsx`, `--clo clo.csv`, `--forms A,B`, `--options M`, `--cancel-mode erase_only\|cross_cancels\|fill_cancels_check` (the IAU sheet supports only `erase_only`, its default; an own sheet is graded under the convention its spec prints, as the desktop app grades it: a different `--cancel-mode`, or a spec that sets no `cancel_mode`, is refused, exit 2), `--multi-review never\|always\|high_stakes`, `--high-stakes`, `--id-scheme iau\|pnu\|ksu\|digits:N`, `--title`, `--course`, `--term`, `--threads N`, `--snapshot-time RFC3339`, `--operator`, `--quiet`, `--reuse-exam-id`. `--id-scheme` defaults to `iau` on the IAU sheet and to the printed ID grid on own sheets. Writes the exports and `DIR/project.omrproj` (refuses an existing project, a sync or network folder (SYS-015), and a second project of the same own-sheet exam unless `--reuse-exam-id`); the folder is owner-only (0700, files 0600), and a run that fails takes away again the folders it made for `DIR` while they are empty. Pages held out of grading (CAP-001, CAP-002, REG-001, IDN-002 …) are listed after the summary, each with its file, page, reason and what to do (R10), student numbers masked to their last 3 digits as in `omr review list` (a scan named by a student number never shows it); a line above them names the next command (`omr review list`, `omr key confirm` or `omr release`), and once the exam is scored the last line names the files to read or print (`results.xlsx`, `report.html`) |
| `omr add <files/folders…> --project DIR [--threads N] [--snapshot-time T] [--operator NAME] [--no-export] [--quiet]` | A later batch (another section, another day): the exam is graded again over every stored original plus the new files (identical to grading everything at once), the key and every review decision carry over (a contradicted human value → SYS-032), a re-imported file is CAP-011; prints its progress on stderr as `grade` does (`grading the exam again: N page(s) on W worker(s)`; none with `--quiet`), then the new batch, pages, booklets before → after, carried decisions and conflicts, then the pages held out of grading as `omr grade` lists them (student numbers masked) |
| `omr key read <key sheets…> (--template \| --spec) --questions N [--forms A,B] --out DIR [--key-sheet-marker 0,9]` | Reads teacher-filled key sheets on their own (every sheet given is a key sheet, §10.1) with the normal recognizer, in memory; writes `DIR/key.csv` (the `--key` layout, one column per version read; a row that is not one confidently read option is left empty, never guessed) and `DIR/key_summary.html` (per version, each question's read answer beside its rectified bubble-row crop, rows to check highlighted; each crop shows the question number printed beside its row). Exit 0 when every version read has every row; exit 5 naming each sheet refused (no marker: e.g. `1111111111` from a sheet registered one row off, shown masked as `•••••••111`; not registered; version not bubbled) and each row to decide. The terminal shows counts only, never the key, and says it is a preview, not an audited confirmation. A `key.csv` already in `DIR` is taken away, even when this read finds no key. A run that fails takes away again the folders it made for `DIR` while they are empty |
| `omr key summary --project DIR [--out FILE]` | Writes the key summary of a graded exam's key sheets (default `key_sheet_summary.html` in the exam folder) and lists the questions that need a decision |
| `omr key confirm --project DIR [--version A] [--answer 7=B \| 7=A\|C \| 7=* \| A:7=B …] [--reason CODE [--note T]] [--operator NAME]` | The instructor confirms the key read from key sheets: refused (exit 6) while a row waits, naming each one; the last version confirmed publishes the key version (`KeyVersionPublished`: source `key_sheet`, each scan's SHA-384 and page, the operator), scores the exam and re-exports. An `--answer` that names no version while several wait is a usage error naming them (`versions A and B wait for confirmation; name one (A:7=B) or pass --version A`, exit 2); once every version is confirmed, `--answer` is refused as the confirmation is (`already confirmed …`, exit 6) |
| `omr key replace --project DIR --key key.csv [--reason CODE [--note T]]` | The whole key (e.g. the real key after `--infer-key`: the SCO-003 `inferred_key` blocker clears); new key version, rescored, re-exported |
| `omr key replace --project DIR --from-key-sheets FILE… [--quiet]` | The audited way to take the key from key sheets after grading (`ExamProject::add_key_sheets`): the files join the exam as named key sheets (originals stored with the scans; a file already graded as a student is graded again as the key sheet; one with a page that cannot be used as a key sheet is refused, as are files whose pages are all blank, and the exam stays as it was; a blank page beside a key sheet is named in a note), the run is held, the key summary written; `omr key confirm` then publishes the key naming them. Refused once a key file has replaced the exam's key sheets. The exam is graded again, with its progress on stderr as `add` prints it (none with `--quiet`). Confirmation warnings name the version and p only (SCO-027), never the key's letter counts |
| `omr key set --project DIR [--form A] --question N --answer B [--reason CODE]` | One entry (a mis-key; `A\|C`, `*` void, `""` missing); new key version with its reason (default `KEY_ERROR`). A question the exam does not have is refused naming its questions (`question 99: this exam has questions 1 to 30`, exit 7) |
| `omr release --project DIR [--reason CODE [--note T]] [--operator NAME]` | Releases the results (the instructor's act, §13.4): refused (exit 6) while anything blocks release, naming each reason and the next command; records `ResultsReleased` and writes the exports again with the Blackboard upload. A later review, key or batch change supersedes the release (`ReleaseSuperseded`) |
| `omr export --project DIR [--out DIR] [--blackboard-column ID]` | Every export again (the folder must not be a sync folder), with a line naming the files to read or print (`results.xlsx`, `report.html`; the CSVs are for other programs); the Blackboard upload only for released results; `--blackboard-column` writes it for that existing grade column (`blackboard_grade_center-column-ID.csv`) |
| `omr review list --project DIR [--lane marks\|identity\|capture\|scoring] [--json] [--reveal] [--crops PNGDIR]` | Open items in queue order (§13.2); a page-level item is followed by its file, page, reason and remedy, and a decision asked about again (SYS-032) by why it is asked; what a reviewer decided before (a version too) is named as decided, in place of a suggestion. Student numbers are masked to their last 3 digits unless `--reveal` (recorded as `PersonalDataViewed`); `--crops` writes each item's crop as an owner-only PNG with a signed manifest, recorded as an export |
| `omr review resolve --project DIR --item ID --decision D [--group] [--reason CODE [--note T]]` | Records a decision as audited events and re-exports. `D`: `A`…, `1`…, Arabic letters, `blank`, `multi:A+C`, `unreadable`, `student:ID`, `not-on-roster`, `form:B`, `ack`, `void`. A probable mis-key (SCO-001, Scoring lane) is decided by a letter (change the key to it), `multi` (accept the key or the flagged option), `void`, or `ack --reason CODE --note T` (keep the key); each key change is an audited key version. A decision other than the engine's proposal needs `--reason` (a §14.4 code such as `AMBIGUOUS_MARK`, `ERASURE_RESIDUE`, `TEMPLATE_MISALIGN`, `ID_CORRECTION`, `DUPLICATE_RESOLVED`; `OTHER` needs `--note`), else exit 6 with the codes to choose from. A decision it does not know is a usage error listing the decisions (exit 2) |
| `omr review resolve --project DIR --item ID --defer \| --escalate \| --rescan` | Queue moves (events) |
| `omr review resolve --project DIR --undo` | Compensates the latest review event |
| `omr bench <corpus…> (--template \| --spec) --questions N --scratch DIR [--threads 1,2,4] [--first 30] [--repeat R] [--out bench.json]` | A2: pages/s per thread count (recognition only, and the full in-memory pipeline); A3: the first `--first` sheets end to end with store and exports. The test exam, with copies of the scans, is kept in `--scratch` (no default) and removed when the run ends |
| `omr import remark <graded.xlsx…> --out DIR [--points FILE] [--dry-run]` | Remark Office OMR's graded Excel exports (spec §3.5, PAR-09; never its `.rmx`/`.aky` files): shows a summary (workbooks, versions, rows, key-sheet rows with masked IDs, the points' source, every Remark total reproduced; never a name or a key letter), then writes owner-only `key.csv` (per-version keys, exact points: `points`, or `points_A`,`points_B` when the versions differ), `clo.csv` (the learning objectives as weight-1 CLO mappings, `status` "imported, needs review", each row's note naming the objective's points and questions in its version; every CLO in domain K, to correct), `version_map.csv` and a signed `manifest.json` (classification, every file's and source workbook's SHA-384), and prints the `omr grade` to run. An import without learning objectives takes away the `clo.csv` an earlier import wrote in `DIR`, unless it was changed since, and says so. Exit 3, with what to do, when the workbooks of a version disagree (naming the files), a total cannot be reproduced (naming the rows), the totals leave points undetermined (naming the questions, with the points another version leaves for them, or a learning objective whose questions the students do not tell apart, with its equal split as a hint) or the Answer Key row holds an AND key (`A+C`): `--points` (`question,points` or `question,points_A,points_B`; empty cells derived) gives them |
| `omr compare remark --project DIR <graded.xlsx…> --out DIR [--points FILE] [--handwritten FILE] [--no-crops] [--queue]` | The parallel run (spec §23.7): the graded exam beside Remark's workbooks of the same sheets, written to `--out` (refused in a sync or network folder, SYS-015): `parallel_run.html` (per question Remark vs ours vs our status, every difference with its bubble-row crop; weighted totals and letters per student; identity differences; the key sheets Remark graded as students and their effect on its reported statistics), `parallel_run_{students,questions,identity}.csv`, `parallel_run_summary.json` and a signed `manifest.json`, every file marked Restricted (head-to-head figures stay inside the university, spec §3.5, Q-08); recorded as `ExportCreated`. The totals are the exam's own (its score run, with its points); points and maxima that differ from Remark's are listed and a differing maximum is warned about; "answers only" (Remark's key and points on our answers) is a separate check of the readings. `--handwritten` (`file,page,student_id`) names a Remark ID that is the handwritten number. The report alone holds nothing, and says so: `--queue` puts every settled difference from an auto-accepted answer in review (MRK-001 `parallel_run_disagreement`), where it holds release until decided, each decision a field label. Prints the counts, the licence-review (Q-08) status as recorded (`licence_review.json` in the private key folder; a recorded refusal stops the comparison) and what holds release |
| `omr clo approve --project DIR --approver NAME [--note TEXT]` | Approves the imported CLO mapping rows (`imported, needs review`, §11.2) after review: an audited `MappingApproved` naming the approver; the TP-154 tables leave the draft watermark; nothing is graded again |
| `omr clo replace --project DIR --clo FILE` | Replaces the exam's CLOs and item → CLO mapping with a CLO file (e.g. the imported `clo.csv` with its domains corrected): audited (`MappingReplaced`), the outcomes recompute from the same scores; imported rows stay proposed until approved |

On Windows and macOS, SYS-015 refuses fewer sync and network folders than on Linux so far: see
*Where exams are kept* in the top `README.md`.

**Names and next commands.** `--operator` and `--reviewer` take your name, and `clo approve
--approver` the approver's, as the audit log records it, checked and written as the desktop
app writes it (`omr_app::app::operator_principal`:
`principal:<name>`, trimmed, inner spaces collapsed; 1 to 64 characters, no colon, no control
character; `principal:Huda A` is read as `Huda A`) before the command reads, creates or opens
anything: a name the log cannot hold is a usage error naming the flag (exit 2). A printed next
command, and a command a notice or a refusal names (`grade with --spec …`, `omr add --project
…`), quotes a path the system's shell would split: in double quotes on Windows, which Command
Prompt and PowerShell both read as one argument (a `\` before the closing quote doubled), in
single quotes elsewhere. `key_sheet_summary.html` quotes its `omr key confirm` the same way.

**Inputs.** Key file (CSV, semicolon or tab separated; UTF-8 with or without BOM, UTF-16,
Windows-1256; CRLF or LF) in the long layout `question,A,B[,points]` (one column per form, and
`points_A`, `points_B` … when the versions carry different points; a
single `key`/`answer` column applies to every form; headerless `1,B` or `1,B,C` too), the wide
layout `form,Q1,Q2,…` (or headerless rows starting with the form letter), or a single column
of answers; entries `B`/`b`, `A|C`, `A/C`, `AC`, `A or C` (any of), `*`/`void` (void), empty
(missing → SCO-003); question numbers `7`, `Q7`, `7.` or Arabic-Indic. A malformed line is
refused with its number and the fix (exit 3). Roster CSV/XLSX with a header row
(`student_id`/`ID`/`الرقم الجامعي`, `name`, `name_ar`/`Name (Arabic)`/`الاسم العربي`,
`section`), possibly below title rows, read as what the file holds whatever its name (a
workbook saved as `.csv` is read as a workbook), as the desktop app reads it; Excel-damaged IDs
are repaired when nothing was lost (`2210345601.0`, full-precision `E+`, leading zeros under
the ID scheme) and refused otherwise (`2.2E+09`); duplicate IDs refuse the roster naming the
file's lines (a workbook's rows), the student number masked (exit 3); warnings go to stderr.
CLO CSV `clo,domain,title[,title_ar][,plo],questions[,weight][,note][,form][,status][,source]`
with question lists like `1-5,9` (`form`: the row maps that version's printed questions only;
`status` "imported, needs review" with `source`: a proposed row, §11.2).
Without `--forms`, the forms come from the key file, else `A,B` for legacy sheets and the
spec's forms for own sheets.

**Folders of scans.** Every command that reads scans (`survey`, `grade` and its `--key-sheet`,
`add`, `key read`, `key replace --from-key-sheets`, `bench`) walks the folders it is given as
its run walks them (`omr_app::ingest::collect_inputs`) and says on stderr, before the run and
also with `--quiet`, what the run will not read: `warning: <folder> could not be read (Mizan
is not allowed to use it): any scans in it are not in this run` for each folder below a named folder
that this user may not open (the run goes on without it), and `left out N file(s) that are not
PDF, JPEG, PNG or TIFF: …` naming the first five by their place in the named folder, then `and
N more`. Hidden dot-files (a Mac's `.DS_Store` and `._` companions), Windows' `Thumbs.db` and
`desktop.ini`, and the trash and system folders of a stick are never named. A named folder is
shown as given; what was found in it is masked as `omr review list` masks it, so a folder or a
file saved under a student number never shows it. A named folder that cannot be read is
refused (exit 3) with what to do, never taken for an empty one.

**Device key and checkpoints.** Every command that changes a project signs a checkpoint of
its audit chain with this computer's ECDSA P-384 key and keeps a copy outside the project, in
the private key folder (`$OMR_KEY_DIR`, else `$XDG_DATA_HOME/omr` or `~/.local/share/omr` on
Linux, `~/Library/Application Support/omr` on macOS, where `XDG_DATA_HOME` is not read, and
`%APPDATA%\omr` on Windows). `review list --reveal` and `--crops`, which record what was shown
or written, sign one too. A file standing where the key folder, or its `checkpoints` folder,
goes stops the command (exit 4) and is named: `<file> is a file, not a folder; move or rename
that file`. An older copy of a project put back in place, a truncated or
re-chained log, or a session snapshot edited outside the program is refused with SYS-011 and what
to do. `manifest.json` carries the signature of the exports.

**When the result files cannot be written.** `grade`, and every command that changes an exam
and then writes its exports again (`add`, `review resolve`, `key confirm|replace|set`,
`release`, `clo approve|replace`), saves the exam first. Each result file is written whole:
its new contents go first to a private copy beside it (`<name>.tmp`), and no file is replaced
before every copy is written, so an export that stops leaves the files an earlier export wrote
as they were, and no copy behind; on Windows a file another program holds open, as Excel holds
a workbook, is found before any file is replaced. Only a file that cannot be replaced even then
(a read-only file on Windows; a folder in its place on Linux and macOS) stops an export part
way, with the files before it already replaced and `manifest.json` still the earlier export's,
until `omr export` writes them all again. When a file cannot be
written (a workbook open in Excel, a full disk), the exam is closed with the change kept, and
stderr says so above the error, which names the file and says what to do about the usual cause
(free some space on a full disk; allow writing to a folder Mizan may not write to, or use
another; close a file open in another program): `omr: the change is saved; only the result
files were not written. Fix the cause below, then run: omr export --project DIR` (`the graded
exam is saved` after `grade`). The exit code is the error's (8 for a file error). Run the
command it names, not the change again. `add` and `key replace --from-key-sheets` say the same
(`the scans are added and saved as batch-2 …`) when it was this computer's copy of the exam's
checkpoint that could not be kept (exit 4).

**Files of an earlier export.** An export removes the files the earlier export of the exam
wrote into its folder and this one does not write again, such as the `-INFERRED` files once
`key replace` puts the real key in force, and says which: `removed 12 file(s) of an earlier
export that this one does not write again: results-INFERRED.csv, …`. Only Mizan's own go: the
files the folder's signed `manifest.json` lists for this exam, as that export wrote them. A file
changed since, a file of your own, another exam's files and the files of another kind of export
stay. On Windows one of them held open in another program stops the export before any file is
replaced, as a result file does: `results-INFERRED.xlsx, written by an earlier export, could not
be removed (…); if it is open in another program, such as Excel, close it`.

**Help.** `omr --help` names the program `omr` (also where its file is `omr.exe`), says each
command in one line of at most 72 characters, and ends with the exit codes and three example
commands; `-h` on a command gives each option in one line, and `--help` adds the details. No
help names a spec section or a name of the code (`help_says_each_command_in_one_short_line_and_names_no_spec_section`
walks every command and option). `omr --version` names the build: `omr 0.1.0-preview.5 (test
build, 8fca75d)`, or `omr 0.1.0 (built from source)` for one you build yourself.

**Progress.** `survey`, `grade`, `add` and `key replace --from-key-sheets` say on stderr how a
run goes, unless `--quiet`: `grading 150 page(s) on 8 worker(s)` (`surveying …`, `grading the
exam again: …`), every 25th page and the last (`25/150 pages (17 %), about 40 s left`, the time
left from the time per page since the first; `150/150 pages (100 %)`), then each step after the pages:
`deciding the answers…`, `matching sheets to students…`, `scoring…`, `saving…`.

**Exit codes.** 0 success (open review items are not an error: the summary line and
`summary.json` say whether release is blocked); 2 a usage mistake or an exam definition refused;
3 input (missing file, a named folder that cannot be read, unreadable key/roster, existing
project); 4 project store; 5 scoring; 6 review decision refused; 7 not found (no graded exam,
unknown item, a question the exam does not have); 8 I/O; 70 internal (a panic is reported as 70,
never Rust's 101). A usage mistake the command finds is printed as `omr: ` and what to write
(`omr: --id-scheme xyz: use iau, pnu, ksu or digits:N`), never as `exam definition:`; one the
parser finds (a missing or unknown flag, a value outside the ones a flag takes such as
`--cancel-mode`, `--multi-review` or `--lane`, a sheet given neither by `--template` nor by
`--spec`) as `omr: ` too, with the usage line, and the questions `survey` still asks as `omr: 1
question to answer before grading (see above): …`. A definition refused keeps `omr: exam
definition: …` (an unknown template, too many questions for the sheet, a sheet spec that cannot
be built). `--snapshot-time` is checked (RFC 3339 UTC) before
any work, and the review flags `--decision`, `--defer`, `--escalate`, `--rescan` and `--undo`
exclude each other, one of them required (clap usage error, exit 2). A resolved item refuses
`--defer`/`--rescan` (exit 6; use `--undo`).

## Tests

`tests/real_world.rs` (synthetic `omr-sim` sheets): a roster with a duplicate ID refused before
grading; day 1 graded with `--infer-key`, day 2 added with `omr add` (booklets 4 → 8), a day-1
file added again (CAP-011, nothing added); `omr key replace` (outputs no longer INFERRED) and
`omr key set --reason KEY_ERROR` (next key version; a malformed answer → exit 6 with the fix);
an override without `--reason` → exit 6 listing codes, `OTHER` without `--note` refused, with
both recorded; `omr release` refused while items are open (exit 6, naming `omr review list`),
then every item resolved and the exam released with its Blackboard upload;
`omr export --blackboard-column` (Username and score only; a malformed column ID → exit 3).
`key_replace_removes_the_exports_of_the_inferred_key_and_says_so`: after `--infer-key`, `key
replace` removes the `-INFERRED` files and names them, keeps a file of the instructor's own, and
the next `export` removes nothing. `a_roster_is_read_by_what_the_file_holds`: a workbook saved
as `class list.csv` and a CSV file named `roster.xlsx`, each listing a student number twice,
are refused before grading (exit 3) naming the workbook's rows 2 and 4 and the file's lines 2
and 4, the number masked; nothing is graded.

`tests/key_sheets.rs` (synthetic IAU key sheets on the committed blank form): `key read` writes
the expected `key.csv` and the summary; a multi-mark row is left empty and named (exit 5), a key
sheet reading `1111111111` is refused; `grade --key-sheet` is held (no `results.csv`, `release`
and `key set` exit 6, `review list` names the hold), `key confirm` refuses the undecided row,
then `--answer A:3=…` confirms: key version 1, `key.csv` equals the key, results written.
`the_confirm_command_runs_as_printed_for_a_folder_with_a_space`: an exam graded into
`OMR Exams/cs211`; the `omr key confirm` its key summary page shows, run as printed by the
system's shell (Command Prompt on Windows, `sh` elsewhere), confirms the key, and `grade` printed
the same command. `the_acting_name_is_recorded_as_the_desktop_app_records_it`: `key confirm
--operator "Huda: A"` exits 2 naming the flag and leaves the key unconfirmed; `"  Huda   A "`
confirms it as `principal:Huda A`. `an_answer_without_its_version_names_the_versions_that_wait`:
with versions A and B waiting, `key confirm --answer 3=B` exits 2 naming both and the two ways
to write it; `an_answer_once_the_key_is_confirmed_is_refused_as_already_confirmed`: after the
key is confirmed, `key confirm --answer 3=B` exits 6 saying so and naming `omr key set`.
`undoing_a_decision_about_a_key_that_has_changed_says_so`: a probable mis-key kept with a note,
then corrected with `key set`; `review resolve --undo` says that its question is not open now.
`tests/real_key_read.rs` (skipped unless `OMR_IAU_PDF_DIR` and `OMR_IAU_KEYS` are set): `key
read` on the instructors' real key sheets; counts only (§4 of `docs/EVIDENCE.md`).

`tests/remark.rs` (synthetic Remark workbooks in Remark's layout, invented IDs and names; IAU
sheets on the committed blank form): `import remark --dry-run` prints the summary (no full ID, no
name) and writes nothing; with `--out` the owner-only key file and its signed manifest
(classification, file and source SHA-384); two questions every student
answered right exit 3 naming them, `--points` settles them; an `.aky` file is refused;
`compare remark` on an exam graded with the imported key prints the Restricted banner and the
counts and writes the six report files.

`tests/acceptance_perf.rs` (A2, A3; `#[ignore]`d timing runs, executed in release one at a time
by `scripts/acceptance.sh`): `omr bench` at 1, 2 and 4 threads (best of 3) on 240 own-form
200-dpi JPEG sheets (`omr-sim`) and on 150 synthetic legacy IAU sheets delivered as 600-dpi
bitonal PDFs of 30 pages (the committed blank form with painted marks, shared with omr-app's
`tests/common`), asserting ≥ 40 recognition pages/s at 4 threads; and the wall time of the
`omr grade` process on exactly 30 sheets of each corpus with key, roster and CLO file (< 3 s).

`tests/cli.rs` (synthetic sheets from `omr-sim`, a dev-dependency): `templates`, `sheet render`,
`grade` with key, roster and CLO file plus a corrupt scan (CAP-001 in the Capture lane, and
the summary names the file, the reason and the remedy),
`review list --json`, `review resolve` and `--undo` (open count restored), a refused decision
(exit 6), `bench` (two thread counts, JSON report); exit codes 2/3/7 and clap usage errors;
`every_printed_sheet_has_its_own_number` (unit test): two forms of a two-page spec, then more
copies and a third form;
`own_form_first_use_with_default_flags`: `templates --example-spec` (a fresh exam UUID each
run), `sheet render` keeping the key in the private key folder (a second render refused
without `--new-key`), grading with the default ID scheme, and a second project of the same
exam refused unless `--reuse-exam-id`; `grade_and_add_mask_a_student_number_in_a_scan_name`: a
corrupt scan saved under an invented student number is listed by `grade`, and with a second one
by `add`, masked to the last 3 digits, and neither command prints a full number on either
stream; `a_file_error_names_the_path_it_happened_on`: sheets rendered into a folder that does
not exist, grading into a folder below a file, review crops whose `manifest.json` cannot be
written, and grading with a file where the key folder keeps its `exams` registry each exit 8
naming that path;
`a_name_the_audit_log_cannot_hold_is_refused_before_anything_is_done`: `grade`, `add`,
`release`, `review resolve`, `key confirm|replace|set`, `clo approve|replace` and `compare
remark` refuse `--operator`/`--reviewer` `"Huda: A"` with exit 2 naming the flag, before they
open an exam or make a folder; `commands_that_read_scans_say_what_a_folder_leaves_out`: a folder
of scans named after a date holds a BMP, a HEIC photo saved under an invented student number,
`Thumbs.db`, `.DS_Store` and a folder saved under another invented number that this user may
not open (no permission on Unix, a deny entry set with `icacls` on Windows; that part is skipped
where the folder can be listed even so, as root); `survey --quiet` and `grade --quiet` name on
stderr that folder, the named folder as given and the number masked, and the two files, the
number masked, never `Thumbs.db` or `.DS_Store`, and `grade` goes on without the folder (7
pages); `add`, `key read`, `key replace --from-key-sheets`, `bench`, `grade --key-sheet` and
`survey --key-sheet`, given a folder holding only `photo.bmp`, name it, then exit 3 as for a
folder without scans; `a_render_that_fails_leaves_no_exam_key`: `--copies 0` and a spec that
sets no `cancel_mode` (exit 2), and sheets into a folder that does not exist (exit 8), leave no
key file in the private key folder or at `--key-out`, and a `--new-key` render whose sheets
cannot be written leaves the key file it was to replace as it was;
`the_commands_render_and_grade_name_quote_a_folder_with_a_space`: in a folder named `OMR Exams`,
the `--spec` that `sheet render` names for a new exam's key file (in its notice, and in its
refusal of a second render) and the `omr add --project` that `grade` names (for an exam already
graded into `--out`, and for the exam the same sheets were graded into) are quoted for the
system's shell, as the next commands are;
`a_new_key_that_cannot_be_written_leaves_the_key_it_was_to_replace` (Windows): with a key folder
that lets a file be deleted but none be added (a deny entry set with `icacls`; skipped where a
file can be added even so), a `--new-key` render exits 8 naming the key file, which still holds
the key of the printed sheets, with no copy beside it and no PDF;
`a_run_that_fails_takes_away_the_output_folder_it_made`: `grade` and `key read` of a folder
without scans into `new/out` exit 3 and leave no `new`, and an `--out` folder that was there
stays; `what_review_list_records_is_signed_into_a_checkpoint`: a plain `review list` leaves this
computer's checkpoint copy as it was, and `--reveal`, then `--crops`, each sign a later one;
`a_saved_change_whose_files_cannot_be_written_says_so`: with a folder where `results.xlsx` goes,
`grade`, then `review resolve`, exit 8 saying that the graded exam, then the change, is saved
and naming `omr export --project`; the decision is kept, and that command writes the files once
the folder is gone, naming `results.xlsx` and `report.html` as the files to read or print; `an_own_sheet_is_graded_under_the_convention_its_spec_prints`: sheets whose
spec prints `CrossCancels` are graded under it without `--cancel-mode`; `--cancel-mode
erase_only`, and a spec that sets none, are refused (exit 2) before the output folder is made,
and `--cancel-mode cross_cancels` is taken; `render_without_a_key_folder_names_the_missing_variable`:
with no private key folder (`OMR_KEY_DIR` and the data folder's variable unset), a bare spec is
refused before anything is written (exit 2), naming that variable (`APPDATA` on Windows, `HOME`
elsewhere) and `--key-out`. Every other test uses its own `OMR_KEY_DIR`.
`help_names_the_program_omr_and_ends_with_the_exit_codes_and_examples`: `omr --help` and `omr
grade --help` name the program `omr`, and the first ends with the exit codes and the examples;
`a_usage_mistake_says_what_to_write_and_is_no_exam_definition`: `grade --id-scheme xyz` prints
`omr: --id-scheme xyz: use iau, pnu, ksu or digits:N` (exit 2, no `exam definition`), and an
unknown `--cancel-mode` and a sheet given by neither `--template` nor `--spec` name what to
write, the output folder not made; `a_refusal_on_a_graded_exam_says_what_the_command_takes`:
`review resolve --decision xyz` lists the decisions (exit 2) and `key set --question 99` names
the exam's questions 1 to 30 (exit 7); `add_says_how_the_grading_goes_unless_quiet`: `add` says
on stderr how many pages it grades on how many workers, the last page at 100 % and the steps
after it, and with `--quiet` none of it.

`src/main.rs`: `help_says_each_command_in_one_short_line_and_names_no_spec_section` walks every
command and option of `omr`: each says what it does in one line of at most 72 characters, and
no help names a spec section or a name of the code; the program is named `omr`.
`a_progress_line_says_the_share_done_and_about_how_long_is_left`: `25/150 pages (17 %), about
50 s left` after 10 s, minutes from a minute on, no time left on the last page, and no pace
before the first.

## Real-data runs (not committed)

```sh
omr grade <uploads>/…Full_Batch_A.pdf <uploads>/…Full_Batch_B.pdf --template iau-ccsit-v1 \
    --questions 29 --infer-key --out <scratch>/e2e/cs522
omr grade <uploads>/…ARTI503…pdf (3 files) --template iau-ccsit-v1 --questions 28 \
    --infer-key --out <scratch>/e2e/arti503
omr bench <uploads> --template iau-ccsit-v1 --questions 29 --threads 1,2,4 --first 30 \
    --scratch <scratch>/bench   # the A3 run spools the originals: keep it in scratch
```

Results are in `crates/omr-app/README.md` (aggregates only).
