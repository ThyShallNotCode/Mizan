# Implementation plan of record (MVP: walking skeleton + proven core)

This file turns `docs/TECHNICAL_DESIGN.md` (the spec) into the first buildable increment. The spec stays authoritative. Where this MVP narrows or defers something, the spec section is named, so the gap is explicit.

## 1. What the MVP must prove

The **common case** (the spec's "standard slice", §2.4, §23.1):
- **Sheets.** The university's own generated A4 sheets: 20–100 multiple-choice questions with 4–5 options, 1–4 forms (variants), and a bubbled student-ID grid.
- **Capture.** ADF scans at 200–300 dpi, grayscale, delivered as JPEG/PNG/TIFF files or as scanner PDFs.
- **Marking.** Pencil or pen fills, including light fills and erasures; `cancel_mode = erase_only`.
- **Downstream.** A roster, an answer key per form, item→CLO mappings with weights and notes, and NCAAA/ABET-style attainment.

| ID | Capability (spec) | Proof (automated) | Target |
|---|---|---|---|
| A1 | Recognition accuracy with calibrated abstention (§8, §23.1) | Held-out semi-synthetic standard slice (`omr-sim`, truth by construction) | Report SER (silent errors per question) and AR (review rate) with the one-sided 95% bound (3/n at k = 0). Goal: 0 observed silent errors on ≥ 50,000 test questions, AR ≤ 1%. A harder slice (light marks, erasures, strong distortion) is reported separately |
| A2 | Throughput (§2.4, §21.1) | `omr bench` on this 4-vCPU container, JPEG at 200 dpi | ≥ 40 pages/s (the spec's 4-core floor); stretch ≥ 100 |
| A3 | Time to first result (§2.4) | 30 sheets end to end | < 3 s |
| A4 | Regrade latency (§10.1) | Key change on 10,000 sheets × 100 items | ≤ 50 ms |
| A5 | Determinism (§8.11, §23.6) | Same corpus at 1, 2 and 4 threads and in shuffled page order | Byte-identical decisions |
| A6 | Identity (§9) | Roster match from the bubbled ID; national ID/Iqama detection; duplicates; not-on-roster | Correct codes: IDN-004 sub-reasons, IDN-005 |
| A7 | Page code (§6.4) | Encode/decode round trip; foreign or forged sheet | 96-bit HMAC-SHA384 tag verified; IDN-002 on failure |
| A8 | Scoring (§10) | Oracle tests: multi-form mapping, rules, exact rationals, Saudi grade scale | Exact match with hand-computed oracles |
| A9 | Outcomes (§11) | Oracle tests: average, threshold-proportion, Taif per-question, FCAR/EAMU, TP-154 B.1 rows, PLO roll-up | Exact match with hand-computed oracles |
| A10 | Exceptions (§13.1, App. A) | Every raised code exists in Appendix A; `UNREADABLE` is never `EMPTY` | Catalogue test plus targeted tests |
| A11 | Desktop UI (§5.2, ADR-001 S7) | Headless screenshots of the main screens; review flow driven through accessible labels | Screens render; scripted review completes |

### Status (acceptance run of 2026-10-17)

Every row was proven by one run of `scripts/acceptance.sh` on the code after the security and
code review fixes: a release build, all `req_a*` tests including the long runs, the common
cases, the adversarial suite `omr-app/tests/adversarial.rs`, the gated real-data runs, and with
`OMR_ACCEPT_A11=1` the desktop rows (A11, dev profile: not timed). The evidence for the
university, with methods and caveats, is [`docs/EVIDENCE.md`](EVIDENCE.md); the figures, with
the digest of the code that was built, are in
[`docs/evidence/acceptance.json`](evidence/acceptance.json). Not proven yet: scoring on the real
exams (no answer keys supplied then) and any platform other than Linux. The instructors' keys
arrived afterwards: scoring on the two real exams with them, and with their key sheets, is
proven by `omr-app/tests/real_iau_scored.rs` (EVIDENCE §4). A second adversarial verification
then reproduced the photo registration fix (F1), the key sheets and flag stability, fixed six more
defects (a fold or feed stall read rows off, four key-sheet cases, flag stability missing from the
exports) and reran the real-data rows (EVIDENCE §3.1.1, `acceptance.json` `real_data.second_round`).
A third round (EVIDENCE §3.1.2, `real_data.third_round`) made a confident probable mis-key block
release until the instructor decides it, made flag stability depend on content only, sent
answers on photographed student sheets to review, gave key sheets read after grading the audited
path, and re-measured throughput. A fourth round (EVIDENCE §5.1, `real_data.fourth_round`) verified
the Remark import and the parallel run: ten defects fixed, each with a regression test (the
points solver overflowed from about 60 questions, a student whose ID Remark wrote as a word
ended the rows, one stray far-corner cell aborted the process, ID matches ignored the answers);
the parallel run on the real exams was performed internally as a development check and its
figures stay inside the university (spec §3.5, Q-08: the licence review is still open). A fifth
round (EVIDENCE §5.2) made the parallel run compare the exam's own grades and queue its
differences so they hold release, refused undetermined learning-objective points and AND keys,
added the audited approval and replacement of imported CLO mappings, and moved every
expectation tied to the real exams out of the repository.

| ID | Status | Measured (shared 4-vCPU container) |
|---|---|---|
| A1 | Pass | Standard slice: 0 silent errors in 50,000 held-out questions (bound 6.0 × 10⁻⁵), AR 0.50 %; hard slice 1 in 50,000, AR 5.9 % (reported). Real IAU sheets: 0 in 4,089 auto-accepted, AR 0.171 % |
| A2 | Pass | 131.4 pages/s (own forms, 200-dpi JPEG), 88.4 pages/s (IAU form, 600-dpi bitonal PDF), 73.2 pages/s (real IAU PDFs), 4 threads; a 500-page PDF through the whole app at 81.9 pages/s, peak memory +276 MiB (the PDF once plus ≈ 100 KB per page) |
| A3 | Pass | 30 sheets end to end: 0.69 s (own forms), 0.72 s (IAU form) |
| A4 | Pass | Key change 12.8 ms (scoring); review action 22.1 ms, key change 17.1 ms (app); a review action with its audited snapshot save 32.6 ms (156 MB snapshot) |
| A5 | Pass | Decision CSV/JSON files byte-identical at 1, 2, 4 threads and shuffled order (own forms, IAU form, and a hostile batch at 1–4 threads); XLSX/HTML/summary/manifest excluded (wall-clock chain head, timings) |
| A6 | Pass | 21 identity oracle tests; all 14 IDN-004 sub-reasons and IDN-005 |
| A7 | Pass | 14 tests; forged and foreign sheets held with IDN-002 through the whole app |
| A8 | Pass | 17 scoring oracle tests |
| A9 | Pass | 12 outcome oracle tests |
| A10 | Pass | 0 unknown exception codes in 241 source files; UNREADABLE never EMPTY through scoring; 15 adversarial tests give each hostile input its Appendix A code (11 defects fixed) |
| A11 | Pass | `crates/shell-slint/tests/req_a11.rs` (13 tests, demo data) and `req_a11_real.rs` (10 tests over omr-app: review and release, New exam (also with key sheets), key replacement, key sheets read in Setup and confirmed through the audited path, flag stability in Results, live grading, added batches, a tampered project); screenshots in `docs/design/screens/` and `docs/design/screens/real/` (the key-sheet screens `setup-keysheet`, `scan-keysheet` included). The tests and screenshots are headless (Linux, and in CI on Windows Server 2025); in a real window it has run only in automated walks over made-up exams, on one Windows 11 PC |

## 2. Scope

**In the MVP:**
- Sheet generation: printable PDF from the template model (§6.1–§6.5), using AprilTag 36h11 corners, row ticks and the QR v3-M page code with the 96-bit tag. A new exam gets a fresh exam ID and page-code key, kept in the user's private key folder, never beside the PDF.
- Semi-synthetic corpus generation (§23.3).
- Image ingest (JPEG/PNG/TIFF) and PDF image-XObject extraction (§7.3).
- The recognition pipeline (§8.2–§8.8), classical cascade (see the deferred list for the CNN).
- Bubbled-ID identity with roster reconciliation (§9.2, §9.5–§9.6, Saudi rules).
- Scoring (§10.1–§10.6), with key sources: a key file, an inferred key (not releasable until the
  real key replaces it) and teacher-filled key sheets (§10.1: read by the same recognizer, named
  with `--key-sheet` or found in the stack by their marker student number, held until the
  instructor confirms the rendered key summary).
- CLO engine (§11.1–§11.4, §11.7 tables).
- CTT item analysis (§12.1–§12.2) with flag stability (§12.2–§12.3: bootstrap shares and
  percentile CIs of r_ir below N = 1,000, Fisher-z above); a probable mis-key at normal
  confidence (SCO-001 ERROR) is a review item that blocks release until the instructor changes
  the key, accepts a second answer, voids the item or keeps the key with a reason and a note.
- SQLite project store with a SHA-384 hash-chained event log (§14.2–§14.4): the session snapshot bound to the chain (`SnapshotSaved`) in one transaction with what it records, projections replayed against their events on open, checkpoints signed with a per-device ECDSA P-384 key and kept outside the project (truncation, re-chained logs and older copies refused with SYS-011), reviewer notes stored by salted reference so they can be erased.
- Privacy controls of §14.2–§14.4 and §19: project folders and exports owner-only (0700/0600, on Linux and macOS), sync and network folders refused (SYS-015; on Windows so far only UNC paths and sync-client marker files, and on a Mac sync folders only at their usual paths or by their marker files and network volumes not yet: see the Windows and macOS items in the deferred list), student numbers masked in CLI output unless revealed, reveals and crop exports recorded in the audit log.
- Migration from Remark Office OMR (§3.5 item 3, PAR-09), narrowed (see the deferred list):
  its graded Excel exports become a key file with exact points per version (checked against
  every total Remark reported, and refused where the export does not determine them), the
  learning objectives as CLO mappings "imported, needs review" (approved or replaced later by an
  audited act, `omr clo`), and a version map; the parallel run of §23.7 compares a graded
  exam's own grades with them in a Restricted report and, on request, queues each settled
  difference for review, where it holds release and its decision becomes a field label (Q-08:
  its head-to-head figures stay inside the university). Remark's binary formats are never read.
- CSV/XLSX/HTML exports (§16.3, §17), listed in a manifest signed with the device key; the release step (§13.4: `ResultsReleased`, superseded by any later change) gates the Blackboard grade-center upload.
- Scans, key sheets or a roster added to a graded exam: it is graded again whole, and every
  review decision carries over (§8.1, §13.4). Wider than the spec's SYS-032: a student given by
  hand who turns up on another sheet is asked about on both sheets (SYS-032 on the first, IDN-005
  on the other). An exam an earlier build left counting one student on two sheets, with a sheet
  that lost its student, or scoring a sheet without a version under a key that was alike for all of
  them, is not released; one released already stays so until it is released again.
- The end-to-end pipeline in `omr-app` with rayon parallelism.
- The New-exam proposal (G-3): a survey of the scans before the exam is defined (one
  recognition pass in memory under a definition that reads every printed row, version and key
  sheet; counts only, no student number; `omr_app::survey`) and a proposal of every value of
  the definition from the evidence, each with its source, that asks when the evidence
  disagrees and gives `define` inputs only when nothing is left to ask (`omr_app::propose`,
  `omr survey`). Its thresholds are untuned (one `Thresholds` struct).
- The `omr` CLI.
- The Slint desktop shell (§5.2): an exams folder by default (demo data only with `--demo`, or in the second window that *See a demo* opens from an empty exams folder, marked on every screen), a New-exam card that checks the scans, proposes every value with its source, asks when the evidence disagrees and grades exactly what it shows, setup with key replacement, live import and added batches, the review queue, results with release and exports, and outcomes.
  - A command's answer: the status line announces each message (politely; a failure, in the
    error tone, at once), and a refusal or failure is said whole under the buttons of the bar
    that ran the command, which stays open until it succeeds. A command that reads or writes
    files says first what started and its buttons wait until it ends. Whether a real window
    draws that line before the command runs is not checked: only the headless window is.
  - File dialogs on every path field (Browse…, and Folder… for scans): native dialogs from the
    binary through `rfd` 0.17.2 (MIT; with `pollster` 0.4, Apache-2.0/MIT; no GTK: the XDG
    desktop portal over D-Bus on Linux, zenity as its fallback), parented to the window. The
    library only describes each dialog (`shell_slint::host`); picked paths are used exactly
    while the field shows them, so a `;` in a file name stays intact. The preferences file
    (`desktop.json`, schema version 1) also keeps the folder each kind of dialog opened last.
  - Exams folders: another folder (or one exam's folder) opened from the Exams screen or
    Settings, the folder read again (F5), the exams open saved and closed on a switch and when
    the window closes, an exam's folder and its exports shown in the file manager (Explorer,
    `xdg-open`, `/usr/bin/open`). Settings keeps the operator's name (validated in `omr-app`,
    recorded from then on), the theme and the review settings for the next start. An exam folder
    that cannot be read is named under the list, with why and what to do.
  - After a run (G-3 D6–D8): grading, an added batch, key sheets confirmed in Setup and a roster
    given there (step 4, `ExamProject::set_roster_file`, the file checked first) write the exports
    on their worker as `omr grade` does (Settings: *Write exports after grading*, on by
    default; a key read from key sheets holds them until it is confirmed), and a notice on
    every screen says how the run ended with its next steps (review, results, the exports
    folder, confirming or replacing the key, the card again), in room every screen gives up
    for it; once a decision or a key change follows, the notice and Results' Export… say the
    exports are older (`omr_app::export::exports_state` compares what they hold with what they
    would hold now). A new exam's grading is
    cancelled from the Scan screen after a confirmation (`omr_app::Cancel`: nothing is
    saved, no folder is left), and so is a roster's matching (the exam keeps the roster it
    had); closing the window while a run is in progress asks first, and a cancelled run is
    waited for before the window closes. The Scan screen says how a run stands: recognising,
    paused, failed, cancelled, or idle once it is complete.
  - Driven as a user drives it, with real pointer clicks and typed keys through a fake host
    (`crates/shell-slint/tests/req_gui_workflow.rs`), on synthetic exams; the screenshots of
    the workflow (the New-exam card with a question and ready, the completion notice, an empty
    exams folder, Settings) are in `docs/design/screens/real/`.
- macOS (§23.6, §24.1), set up in CI and in the release workflow; no one has used Mizan on a
  real Mac yet (see macOS in the deferred list):
  - CI runs `scripts/check.sh` on macOS 15 on Apple silicon (`macos-15`) and on Intel
    (`macos-15-intel`), checks that `omr` and `omr-desktop` link only libraries every Mac has
    (in `/usr/lib` and `/System/Library`), and renders the screenshots headless on both legs,
    never over the committed ones; only the Apple silicon leg keeps them, as a workflow artifact,
    for 3 days.
  - The release workflow's macOS leg makes a universal (Apple silicon and Intel) `Mizan.app` in
    a `.dmg` and `omr` in a `.tar.gz`, for macOS 11 or later, signed ad hoc and not notarized
    (`packaging/macos/build-app.sh`, `Info.plist.in`). `Info.plist.in` gives the reasons macOS
    shows when it asks whether Mizan may read files in Desktop, Documents or Downloads, on a USB
    stick or an external disk, or on a network volume, and lets a Mac with two graphics chips
    stay on the integrated one; `the_mac_app_says_why_it_asks_for_files_in_plain_words`
    (`crates/shell-slint/tests/req_plain_words.rs`) checks the template on every system, and
    `build-app.sh` checks the Info.plist it builds, as text and with `plutil`
    (`packaging/macos/check-info-plist.sh`). A failed Mac build cannot hold back the Windows and
    Linux pre-release, which is then published without the Mac downloads and says so in its
    notes.
  - The private key folder, which also holds the desktop's preferences, is
    `~/Library/Application Support/omr` (`OMR_KEY_DIR` still overrides it; `XDG_DATA_HOME` is
    not read on a Mac). The exams folder defaults to `~/OMR Exams`, as on Linux.
  - Started from Finder, the Dock or Launchpad, the desktop passes over the `-psn_…` argument
    macOS may add, says why it cannot start in a window (see packaging below), and shows folders
    with `/usr/bin/open`, named by its full path.
  - The window writes its shortcuts as a Mac does, in Apple's symbols and order (⌘D, ⇧Enter;
    Control, Option, Shift, Command when several are held), all worded by
    `shell_slint::platform`: the markup's through the `Shortcuts` global, Review's decision
    chips through their view-model. Settings' folder button reads *Show in Finder*. Slint
    reports the Command key as Ctrl and the Control key as Meta there: with Meta held, as with
    Alt, Review's keys, the window's shortcuts, the Exams table's keys and a key cell's letters
    do nothing.
  - On every system, the blind-verify help, Settings and a key cell's refusal say "the answer",
    "answer letters" and "Type an answer letter" where they said "an option key", "option
    letters" and "Type an option letter" (Option is a key on a Mac), and Tab or Shift+Tab into a
    text field selects its text, so what is typed replaces it (Slint's text input did so by
    itself on Windows and Linux only).
  - The app icon `packaging/macos/Mizan.icns`, drawn by
    `crates/shell-slint/examples/brand_icons.rs` from the brand vectors and two small-size ones
    (`crates/shell-slint/ui/assets/brand/icon-mac-16.svg`, `icon-mac-32.svg`): its 16 and 32 px
    images at 1x are ARGB (`ic04`, `ic05`), every other entry PNG;
    `crates/shell-slint/tests/brand_icons.rs` checks that the committed file is what the example
    draws.
  - Slint 1.19.1 (since 2026-12-02): a clock that steps back, as on some Apple silicon Macs, no
    longer stops the window (`req_a11_a_clock_that_runs_backwards_never_stops_the_window`).

**Deferred, with the spec section that owns each:**
- The CNN/conformal stage of the cascade (§8.7 steps 3–6); the MVP uses calibrated classical features plus hysteresis.
- Handwritten name HTR (§9.4 channel C).
- Typst rendering (§6.2): the MVP renders through SVG behind the same API.
- TWAIN/eSCL capture agents (§7.1) and hot-folder watching; the MVP imports files and folders (`omr grade`, `omr add`, the desktop's New exam and Add scans). A folder is read with its subfolders, without the `._` files a Mac writes beside the files it copies to a USB stick or a network share and, below the folder named, without hidden folders (any whose name starts with a dot, such as `.Trashes` and `.Spotlight-V100`) or Windows' `$RECYCLE.BIN`, `RECYCLER` and `System Volume Information`, so the deleted scans in a stick's trash are not graded; a folder named directly is read even so (`omr_app::ingest::collect_paths`). The desktop's `--remark` folder of workbooks leaves out `._` files too.
- SVG and PNG sheet output (§6.2); `omr sheet render` writes PDF.
- Packaging and installers (§24; the macOS test build: see macOS above). The desktop app's tests and screenshots are headless (testing backend and software renderer). In a real window it has run only in automated walks over made-up exams on one Windows 11 PC, at 150 % scaling: they opened all seven screens and closed it. Nobody has worked in it by hand, and its native file dialogs (the Windows dialog, the XDG desktop portal, zenity), the file manager it opens and the startup message box have never been shown (the tests drive a fake host). Built so far: the app icon and version resource in both Windows executables (`omr-winres`, no resource compiler); the build's version and commit, and whether it is a test build, compiled into both programs (`omr_app::build`, from `MIZAN_BUILD_VERSION`, `MIZAN_BUILD_COMMIT` and `MIZAN_BUILD_KIND`; a signed build sets the first two only) and shown by `--version`, in Settings, in the report and in the workbooks; startup errors shown in a window (the system's message box when no window of the app can open) by the GUI-subsystem release build of `omr-desktop.exe`, which has no console, and by a macOS release build, or a Linux one with a display, whose error output is not a terminal, as when Finder, the Dock, Launchpad or the applications menu starts it (one whose error output is a terminal prints them there only); the operator name from `USERNAME` on Windows; a Linux desktop entry with its icon in the release archive; and in every download a note for its own system, `BUILD.txt`: the build, the program to open, where Mizan keeps exams and settings, and how to update and remove it (the release workflow checks the note).
- The Windows platform layer. Windows is built and tested in CI on Windows Server 2025 (MSVC), but these are deferred:
  - the §14.2 Windows signals (`GetDriveTypeW`, the file-system type, Cloud Files sync roots, which include OneDrive Known Folder Move);
  - owner-only ACLs (§19.3);
  - keys protected with DPAPI in the local, not roaming, profile (§19.2);
  - path identity by canonical path (the exam registry compares `std::path::absolute` forms, so another case or an 8.3 short name of the same folder counts as another project).
- The C runtime: the executables link it statically (`.cargo/config.toml`, `+crt-static`) instead of the app-local MSVC runtime of §24.1 and §22.6 row 15; the MSI work (§24.1) settles which one ships.
- macOS CI and test builds, where they differ from the spec:
  - CI (§23.6): the Mac legs, like the Linux and Windows ones, run on GitHub-hosted runners
    (macOS 15 on Apple silicon and on Intel, the systems §23.6 lists) and fetch crates from
    crates.io, where §23.6 asks for self-hosted runners on university infrastructure (Mac VMs
    on Apple hardware) behind the §19.7 egress allowlist, crates from the in-Kingdom mirror
    only, and no GitHub-hosted runner. The release workflow's Mac leg runs on a GitHub-hosted
    Mac too.
  - Signing (§24.1, §24.2): the Mac test builds carry an ad-hoc signature, which names no signer
    and needs no certificate, where the spec gives CI builds the internal test-signing
    certificate, trusted only on CI and test VMs (the Windows and Linux test builds carry no
    signature at all). With no Developer ID and no notarization, macOS blocks their first start
    until the user allows it in the system's security settings. Developer ID signing,
    notarization and stapling, and a `.pkg` for MDM, belong to the release enclave if macOS
    ships (Q-29): none of it is set up.
- The macOS platform layer and the rest of the Mac work. No one has used Mizan on a real Mac yet,
  and these are deferred:
  - quitting with Command+Q or *Quit* in the Dock, or logging out, ends the app without the
    question the close button asks while a run is going, and without the wind-down that ends
    the run and closes the open exams (the owner decides the fix);
  - no app menu beyond the one Slint provides; Command+W does nothing;
  - Scan's *Pause* reads ⌘Space, which macOS keeps for Spotlight (an owner decision; only the
    demo can pause);
  - Bksp, Backspace and Enter keep their PC names (Apple's keyboards say delete and return), and
    F1, F2 and F5 need the fn key on most Mac keyboards;
  - sync and network folders (§14.2): iCloud Drive (`~/Library/Mobile Documents`), the folders
    in `~/Library/CloudStorage` and the other sync folders at their usual paths or with their
    marker files are refused, but Desktop and Documents kept in iCloud are not detected
    (`NSURLIsUbiquitousItemKey`), and network volumes (SMB, AFP, NFS) are not refused (`statfs`:
    `MNT_LOCAL`, `f_fstypename`);
  - if the user answers Don't Allow when macOS asks whether Mizan may read files in Desktop,
    Documents or Downloads, on a USB stick or an external disk, or on a network volume, the
    check for sync clients skips the folders it cannot read there without saying so
    (`omr_store::location`);
  - Finder shows an exam's `project.omrproj` as a plain folder, not one document:
    `packaging/macos/Info.plist.in` exports no package type (`LSTypeIsPackage`, a UTI conforming
    to `com.apple.package`), which §14.1 asks for;
  - on macOS 11 to 13, a scan that iCloud has removed from the disk is a hidden
    `.<name>.icloud` placeholder, which reading the folder skips without saying so;
  - the store asks macOS to flush its commits to the disk itself (`fullfsync`, `F_FULLFSYNC`,
    §14.2); whether USB sticks and network volumes do so is not checked;
  - the window's fonts (IBM Plex, built into the program) have no ⌘, ⇧, ⌥ or ⌃, so these come
    from a font of the system; nobody has seen them on a Mac yet;
  - the smallest window (1280 × 800) does not fit below the menu bar on a screen of that size;
  - App Nap may slow a run while the window is hidden; nothing prevents it yet;
  - no icon in the macOS 26 style, and the margin the macOS 11 grid leaves for a shadow is fully
    transparent (an owner decision);
  - `scripts/acceptance.sh` reads `/proc/loadavg` and runs `nproc`, which a Mac lacks;
  - the sandboxed parser helper of §4.4 is not built on any system; on a Mac the spec makes it a
    signed helper app of its own, with only the App Sandbox entitlement;
  - after a start from Finder, a relative path typed into a path field resolves against the root
    folder `/`;
  - started from Finder, the app may have only 256 files open at once (macOS's default, which
    Mizan does not raise), and every exam opened stays open, with its database and its lock,
    until another exams folder is opened or the window closes, so once about 60 exams are open
    in one session, opening another can fail;
  - the project lease names the host "localhost" unless `HOSTNAME` is in the environment;
  - run from a terminal, `Mizan.app/Contents/MacOS/Mizan` calls itself `omr-desktop` in its
    usage text;
  - a `._` file picked by hand in a file dialog is still taken as a scan (an owner decision).
- Cross-OS decision identity (§9.4, §23.6): one test compares the decisions on nine synthetic
  sheets with a committed digest, the same for every system
  (`crates/omr-app/tests/decision_digest.rs`). The full gate of §23.6 is not built, and the
  decision paths do not use the pure-Rust `libm` yet.
- The Skia renderer of ADR-001 (§5.2, §5.3): the desktop app is built with Slint's default
  renderers, FemtoVG (OpenGL) and the software renderer; `renderer-skia`, and
  `renderer-skia-software` for RDP/VDI, are not enabled (adopting them is the owner's decision).
- Keyboard scrolling of read-only lists (§20.3): PageUp, PageDown, Home and End scroll the main
  list of Exams, Setup, Results and Outcomes. Any other list whose lines take no focus (for example
  the Scan activity log, Setup's CLO and key-sheet lists, the lists of a Remark import) scrolls by
  wheel and scroll bar only.
- Streaming ingest (§7.4) and the per-run decode budget and per-page watchdog (§22.3–§22.4): files are size-checked before they are read and images by their header before they are decoded, but each input file is read whole into memory.
- The read-access log (§19.5 `access_log`): reveals of student numbers and crop exports are audit events; views in the desktop app are not logged.
- Licence enforcement (§5.4: `cargo-deny`, the notices file).
- Server mode (§15).
- Blackboard/Banner connectors (§16.1–§16.2).
- The DOCX filling of official NCAAA blanks (§11.7): the MVP emits the TP-154 tables as XLSX/CSV/HTML.
- Read-only opening, with an upgrade prompt, of an exam a newer version saved (§14.7): every open refuses it (SYS-016) and says to open it with that version or to update Mizan.
- Encryption at rest and the key hierarchy (§19.2); the MVP uses plain SQLite and owner-only files, with hooks noted.
- The AI pack (§18).
- The rest of the Remark migration (§3.5 items 3, 5, 6; §16.3; §23.7): Remark's CSV and SPSS
  exports (only the graded `.xlsx` Advanced Grade export is read); AND keys and partial credit
  (`A+C` is refused, not scored); version-mapping and scaled-score tables; Remark's response
  data as an assessment of its own (TP-154 needs the scans graded here); Remark-compatible
  exports; in the parallel run, the class learning-objective report (each student's objective
  subtotals are compared), verify items and two-principal adjudication of its differences
  (§13.4), and a run in the enclave or on the exam control unit's machines.
- Phone capture (§7.6) and the phone slice's own calibration (§8.10 step 7): live capture,
  bursts and on-device gates are not built. Photos given as files are read (the CS 522 key
  photos read 58 of 58): a page is a camera capture when its file says so (a colour JPEG placed
  below 200 ppi, a camera's EXIF) or its registration does (camera path, one-pitch correction,
  anisotropy above 2 %), which widens the decision band; because the slice is not calibrated,
  every answer on a photographed **student** sheet goes to review (MRK-001
  `uncalibrated_capture`), and key-sheet photos are confirmed by the instructor as every key
  sheet is.
- Parts of the version and key backstops (§10.3; built: undeclared versions held, identical
  versions scored under the shared key, key answers beyond the count named, own sheets' cancel
  mode from the spec, labelled keys never copied, group confirmation only by 10 nats):
  - students' rows beyond the question count (G-3 design, G4): the recognizer decides only
    the exam's rows of a student's sheet, so answers past a count typed too low are not seen
    there (key files and key sheets name theirs; the New-exam survey covers the desktop);
  - SCO-005 `near_chance` stays a score-run notice, not a review item (an owner decision, G6);
  - a batch MRK-018 for confident marks below the last question on many sheets (review
    finding E5);
  - reusing the survey's page measurements for the grade (each pass reads the pages);
  - `omr grade` keeps its default versions (A,B without a key file that names them) and does not
    take them from the proposal (`omr survey` prints them);
  - the desktop's New-exam card (G-3 D5) takes the sheet and the student-number scheme as
    typed text (checked by the proposal), not from lists (the cancel mode is the sheet's;
    second review is chosen from its three choices); a survey it
    stops or replaces runs to its next stage before it ends; `omr-desktop --grade` defines the
    exam from its flags, as `omr grade` does, without the card;
  - the setup's provenance (each value with its source, `ExamDefinition::provenance`) is
    recorded only for exams defined from a proposal; the survey's own counts are not stored;
  - `omr grade --key` and `omr key replace` read headerless key rows that start with a letter
    by the question count (a row as long as the count holds answers alone, else its first
    cell is its version); the New-exam proposal asks when the count allows both readings and
    gives the definition the one it shows (`Inputs::key_rows_labelled`);
  - the proposal's note on sheets without a version follows the key file's shape: a key with
    a column per version (or a Remark import) whose keys happen to be equal still notes a
    version review, although grading scores those sheets under the shared key;
  - a stack whose only key is a key sheet with a blank version bubble, on a one-version exam:
    the proposal asks for a key sheet of the version the students bubble (rule 5), although
    grading reads the blank key sheet as that version's;
  - the IAU student-ID scheme accepts intake years up to 2030 only (§9.2).
- Parts of the file dialogs (G-3 D2): drag-and-drop of files onto the window (it needs an
  unstable Slint feature and works on X11 and Windows only); a Folder… button for Remark's
  workbooks (the import reads named files only: the dialog picks several).
- Parts of the end of a run (G-3 D6): Export… and Release… in Results still write on the UI
  thread (a worker needs the project closed and reopened, as an added batch does: a run kind
  of their own); *Edit and grade again* refills the card without a Remark import (it is read
  again).
- Parts of the exams folder (G-3 D3, D9): a menu of the recent folders (the preferences keep
  the last five); Explorer selecting the results file (`explorer /select`); opening a large
  folder reads every exam on the UI thread, twice (the listing and the dashboard row), not on
  a worker with a progress line; the operator's role in the audit trail stays "Instructor".
- Parts of cancelling a run (G-3 D7; built in `omr-app`: `Cancel` stops a new exam's grading
  or a survey before anything is stored):
  - a cancelled run keeps nothing and cannot be resumed (§22.4 keeps the completed pages and
    the job resumable): the operator grades the scans again;
  - cancelling an appended batch (or a roster or key sheets given after grading): its store opens
    the run (a new scan batch, the new originals and their page rows spooled) before the pages are
    read, so a cancel there ends as a failed append does: the exam's results stay as they were,
    that batch stays open in the log and the spooled originals and page rows stay; adding the
    same files again adds each page once (it keeps the stopped batch's ID), never refuses it;
  - `omr` sets no cancel on Ctrl+C: its exit code 130 is reserved for `AppError::Cancelled`,
    which only a caller holding the token raises (the desktop's *Cancel grading* and *Stop
    matching*);
  - the desktop's Scan screen cancels a new exam's grading and stops a roster's matching; an
    added batch, or key sheets confirmed in Setup, can be cancelled only by closing the window
    (they end as described above), until it is decided whether a stopped batch removes its open
    batch and spooled originals or says plainly what stays.
- Parts of a roster after grading (G-3 D8; built in `omr-app`: `ExamProject::set_roster`
  identifies a graded exam again against a roster given later, or a replacing one):
  - the exam row's `identity_mode` stays the mode the exam was created with (`candidate_number`
    for an exam graded without a roster): the roster given later is recorded by
    `RosterReplaced` and by the identity runs that name its snapshot (the roster in force), and
    the row is not projected from them (nothing decides from it);
  - its run opens a scan batch with no scans, as an appended batch does, for the runs it
    names; a roster cannot be removed from an exam;
  - `omr roster set --project DIR roster.csv` (CLI parity) is not built.

## 3. Crates and ownership

The crate map follows spec §4.3 (MVP subset). The dependency rules R1/R2/R6/R8 are enforced by `cargo test -p omr-archtest`.

| Crate | Owns |
|---|---|
| `omr-model` | Shared types and the Appendix A exception catalogue (generated: `scripts/gen_exception_catalogue.py`) |
| `omr-forms` | Template model, layout geometry, page code, rendering (`render` feature) |
| `omr-sim` | Semi-synthetic marks and capture simulation, corpus writer with ground truth (test/bench only, R8) |
| `omr-imaging` | Decode, grayscale normalisation, illumination, sampling, homography/RANSAC |
| `omr-recog` | Page ID, fiducials, registration, features, classification, per-question decisions |
| `omr-identity` | Roster, ID-grid decoding, Saudi ID rules, fusion, assignment |
| `omr-pdf` | Image-XObject extraction from scanner PDFs |
| `omr-scoring` | Keys, forms, policies, L0–L6, grade scales |
| `omr-outcomes` | Frameworks, item→CLO/PLO maps, attainment policies, NCAAA/ABET tables |
| `omr-analytics` | CTT and mis-key detection |
| `omr-store` | SQLite project, SHA-384 event chain |
| `omr-report` | CSV/XLSX/HTML exports and report tables |
| `omr-app` | Pipeline, scheduler, review queue, view-models (the only place with thread pools) |
| `omr-cli` | The `omr` binary |
| `shell-slint` | Desktop UI binding only |
| `omr-archtest` | Architecture fitness tests |

## 4. Engineering rules for every work package

- **Rust and safety.** Rust 2024; `#![forbid(unsafe_code)]` in every crate (R6). Errors use `thiserror`; library code does not `unwrap()` on input-dependent paths.
- **I/O and parallelism (R4).** Engine crates (`omr-imaging`, `omr-forms`, `omr-recog`, `omr-identity`, `omr-scoring`, `omr-outcomes`, `omr-analytics`) do no file or network I/O and create no thread pools. They take bytes or images and return values. Parallelism belongs to `omr-app`.
- **Determinism.** Decisions compare fixed-point values (`omr_model::Darkness`, `LogitMilli`) with hysteresis. No `HashMap` iteration order may leak into outputs. Random generators are seeded explicitly.
- **Exceptions** are only built through `omr_model::Exception::new`/`must`, so every code and severity is checked against Appendix A.
- **Key-blindness (R2).** Recognition never sees a key. Scoring consumes recognition's `Response`s.
- **Tests.**
  - Each crate has unit tests.
  - Properties use `proptest` where invariants exist.
  - Requirement-level tests are named `req_a<N>_...` after the table in §1.
  - Golden fixtures live under `crates/<crate>/tests/golden/` and are changed only together with evidence (R9 spirit).
  - Tests never write to the user's private key folder: a test that grades, opens, signs or exports an exam first calls its crate's `private_key_dir` (a temporary folder for the process), and one that starts `omr` sets `OMR_KEY_DIR`.
- **Checks before finishing a package.** These must pass:
  - `cargo fmt --all`;
  - `cargo clippy --workspace --all-targets -- -D warnings` for the crates touched;
  - `cargo test` for the crates touched, plus `-p omr-archtest`.

## 5. Commands

```sh
scripts/check.sh            # fmt check, clippy, all tests, architecture rules
cargo run -p omr-cli -- --help
```
