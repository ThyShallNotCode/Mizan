//! Ingest (§7.3, §7.4): files and folders in, pages out. PDF pages through `omr-pdf` (image
//! XObjects, no rasterising), JPEG/PNG/TIFF through `omr-imaging`; a multi-page TIFF (a scanner
//! batch) gives one page per image directory. Every page is isolated: a corrupt or unsupported
//! input becomes CAP-001 (or CAP-004) on that page, naming the file and what to do (R10), and
//! the batch goes on. File I/O lives here (R4: only `omr-app` and the CLI touch files).

use crate::AppError;
use crate::engine::WORKING_DPI;
use omr_imaging::{CaptureKind, GrayImage};
use omr_model::exceptions::Target;
use omr_model::{Exception, Scope, Severity};
use omr_pdf::{ExtractOptions, PageOutcome, PageRaster, PdfDocument};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Kind of an input file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SourceKind {
    /// Scanner PDF.
    Pdf,
    /// JPEG, PNG or TIFF image.
    Image,
}

/// Extensions accepted when walking folders.
pub const EXTENSIONS: &[&str] = &["pdf", "jpg", "jpeg", "png", "tif", "tiff"];

fn kind_of(path: &Path) -> Option<SourceKind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => Some(SourceKind::Pdf),
        "jpg" | "jpeg" | "png" | "tif" | "tiff" => Some(SourceKind::Image),
        _ => None,
    }
}

/// Whether `path` is an AppleDouble file: the `._<name>` companion a Mac can write beside each
/// file it copies to a USB stick or a network share (`._scan017.pdf` beside `scan017.pdf`),
/// still there when the stick is read on Windows or Linux. It holds a few bytes of Mac
/// metadata, never a scan or a workbook, though its name ends like one, so every folder listing
/// that picks input files by extension leaves it out, unreported.
pub fn is_appledouble(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|n| n.as_encoded_bytes().starts_with(b"._"))
}

/// Whether the walk below a named folder leaves out folder `e`: one a system keeps for itself on
/// a USB stick or a disk, never one a scanner writes into. That is a hidden (dot) folder, such as
/// a Mac's trash `.Trashes/<uid>/` and Linux's `.Trash-<uid>/files/` (both keep a deleted file's
/// name), `.Spotlight-V100`, `.fseventsd`, `.TemporaryItems`, a network share's `.AppleDouble/`
/// (Mac metadata under each file's own name) and an app-managed `.omr-done/` (§7.4); or one of
/// Windows', in any case: `$RECYCLE.BIN` (a deleted file as `$R…` beside its `$I…` record),
/// the older `RECYCLER`, and `System Volume Information`. The listing of an exams folder leaves
/// it out too ([`crate::vm::exams_folder`]): an exam in it is a deleted or a system copy.
pub(crate) fn is_system_folder(e: &walkdir::DirEntry) -> bool {
    let name = e.file_name();
    e.file_type().is_dir()
        && (name.as_encoded_bytes().starts_with(b".")
            || ["$RECYCLE.BIN", "RECYCLER", "System Volume Information"]
                .iter()
                .any(|s| name.eq_ignore_ascii_case(s)))
}

/// Whether `path` is a file a system keeps beside a user's files, never a scan: a hidden (dot)
/// file, such as a Mac's `.DS_Store` and `._` companions ([`is_appledouble`]), or the
/// `Thumbs.db` and `desktop.ini` Windows writes into a folder of pictures, in any case.
fn is_system_file(path: &Path) -> bool {
    path.file_name().is_some_and(|n| {
        n.as_encoded_bytes().starts_with(b".")
            || ["Thumbs.db", "desktop.ini"]
                .iter()
                .any(|s| n.eq_ignore_ascii_case(s))
    })
}

/// What files and folders expand to ([`collect_inputs`]): the input files, and what the walk
/// of the folders could not read or left out, so that a scan missing from a run can be traced.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InputFiles {
    /// The input files, as [`collect_paths`] returns them.
    pub files: Vec<PathBuf>,
    /// Folders below a named folder that could not be read, each with why, in words
    /// ([`crate::export::io_words`]), in path order: any scans in them are not in `files`.
    pub unreadable: Vec<(PathBuf, String)>,
    /// Files in the named folders that are not PDF, JPEG, PNG or TIFF, left out of `files`, in
    /// path order. The files a system keeps beside a user's are not listed: hidden dot-files
    /// (a Mac's `.DS_Store` and `._` companions) and Windows' `Thumbs.db` and `desktop.ini`.
    pub left_out: Vec<PathBuf>,
}

/// Expands files and folders into the input files, folders walked recursively in name order,
/// and lists what the walk could not read or left out ([`InputFiles`]). A path that does not
/// exist is an error; files of other types inside folders are left out, and so are a Mac's `._`
/// companions ([`is_appledouble`]) and everything in the trash and system folders below a named
/// folder (`is_system_folder`: hidden dot-folders such as `.Trashes`, and Windows'
/// `$RECYCLE.BIN`), so a stick's root folder can be named. A folder named directly is walked
/// even so, as a named file is taken as given; an explicitly named file of an unknown type is
/// an error, and so is a named folder that cannot be read (or whose listing breaks off): it is
/// never taken for an empty one. A folder below it that cannot be read is listed, so that a run
/// can go on without it and say so. Finding no input file is not an error here
/// ([`collect_paths`]).
pub fn collect_inputs(inputs: &[PathBuf]) -> Result<InputFiles, AppError> {
    let mut found = InputFiles::default();
    for p in inputs {
        if p.is_dir() {
            let mut files = Vec::new();
            let walk = walkdir::WalkDir::new(p)
                .sort_by_file_name()
                .into_iter()
                .filter_entry(|e| e.depth() == 0 || !is_system_folder(e));
            for entry in walk {
                let e = match entry {
                    Ok(e) => e,
                    Err(e) => {
                        let why = e
                            .io_error()
                            .map_or_else(|| e.to_string(), crate::export::io_words);
                        match e.path() {
                            Some(at) if e.depth() > 0 => {
                                found.unreadable.push((at.to_path_buf(), why));
                            }
                            // the named folder itself, or a listing that broke off
                            _ => {
                                return Err(AppError::Input(format!(
                                    "{}: this folder cannot be read ({why}); allow access to it, \
                                     or copy the scans to a folder you can open",
                                    shown(p)
                                )));
                            }
                        }
                        continue;
                    }
                };
                if !e.file_type().is_file() {
                    continue;
                }
                let f = e.into_path();
                if kind_of(&f).is_some() && !is_appledouble(&f) {
                    files.push(f);
                } else if !is_system_file(&f) {
                    found.left_out.push(f);
                }
            }
            files.sort();
            found.files.extend(files);
        } else if p.is_file() {
            if kind_of(p).is_none() {
                return Err(AppError::Input(format!(
                    "{}: not a PDF, JPEG, PNG or TIFF file; leave it out, or save the scan as \
                     PDF or TIFF (every scanner can)",
                    shown(p)
                )));
            }
            found.files.push(p.clone());
        } else {
            return Err(AppError::Input(format!(
                "{}: no such file or folder; check the path",
                shown(p)
            )));
        }
    }
    // A folder named twice, or one inside another named one, is listed once.
    found.unreadable.sort();
    found.unreadable.dedup();
    found.left_out.sort();
    found.left_out.dedup();
    Ok(found)
}

/// `path` as a refusal names it: a student number in it masked.
fn shown(path: &Path) -> String {
    crate::export::mask_numbers(&path.display().to_string())
}

/// The input files that files and folders expand to ([`collect_inputs`], which also lists what
/// the walk could not read or left out); finding none is an error.
pub fn collect_paths(inputs: &[PathBuf]) -> Result<Vec<PathBuf>, AppError> {
    let found = collect_inputs(inputs)?;
    if found.files.is_empty() {
        return Err(AppError::Input(
            "no input files (PDF, JPEG, PNG, TIFF) found; check the folder path (scanners can \
             save as PDF or TIFF)"
                .into(),
        ));
    }
    Ok(found.files)
}

/// One input file held in memory.
#[derive(Clone)]
pub struct SourceFile {
    /// Path as given.
    pub path: PathBuf,
    /// File name (no folders: report-safe).
    pub name: String,
    /// Bytes.
    pub bytes: Arc<[u8]>,
    /// SHA-384 (hex) of the bytes.
    pub sha384: String,
    /// Kind.
    pub kind: SourceKind,
}

impl std::fmt::Debug for SourceFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SourceFile({}, {} bytes)", self.name, self.bytes.len())
    }
}

/// Largest input file read (§7.4: ≤ 2 GB), checked before anything is allocated.
pub const MAX_FILE_BYTES: u64 = 2_000_000_000;

impl SourceFile {
    /// Wraps bytes already in memory.
    pub fn from_bytes(path: &Path, bytes: Vec<u8>) -> Option<Self> {
        Self::from_shared(path, bytes.into())
    }

    fn from_shared(path: &Path, bytes: Arc<[u8]>) -> Option<Self> {
        let kind = kind_of(path)?;
        let sha384 = omr_store::jcs::sha384_hex(&bytes);
        Some(Self {
            path: path.to_path_buf(),
            name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            bytes,
            sha384,
            kind,
        })
    }

    /// Reads a file straight into its shared buffer (a `Vec` converted afterwards would hold
    /// the file twice at the peak). A file over [`MAX_FILE_BYTES`] is refused unread. A file that
    /// cannot be read is said in words ([`crate::export::read_words`]), never with the system's
    /// error number.
    pub fn read(path: &Path) -> Result<Self, String> {
        use std::io::Read;
        let words = |e: std::io::Error| crate::export::read_words(path, &e);
        let mut f = std::fs::File::open(path).map_err(words)?;
        let len = f.metadata().map_err(words)?.len();
        if len > MAX_FILE_BYTES {
            return Err(format!(
                "file of {len} bytes exceeds the {MAX_FILE_BYTES}-byte input limit; split the \
                 scan batch into smaller files"
            ));
        }
        let mut bytes: Arc<[u8]> = std::iter::repeat_n(0u8, len as usize).collect();
        let buf = Arc::get_mut(&mut bytes).expect("a new buffer has one owner");
        f.read_exact(buf).map_err(words)?;
        Self::from_shared(path, bytes).ok_or_else(|| "unknown file type".to_string())
    }
}

/// An opened source: a parsed PDF, an image, a multi-page TIFF, or a refusal.
pub enum OpenSource {
    /// A PDF document (pages extracted lazily, in parallel).
    Pdf(Arc<PdfDocument>),
    /// A single image.
    Image,
    /// A TIFF with more than one page (or a damaged page chain): one page per image directory;
    /// a chain that breaks off adds one CAP-001 page for the lost rest.
    Tiff(Arc<omr_imaging::TiffPages>),
    /// The file could not be opened: every page of it is CAP-001.
    Broken(String),
}

/// What an operator does about a file that cannot be read (R10).
pub const REMEDY_FILE: &str =
    "rescan the sheets, or copy or export the file again from the scanner, then add it";

/// Opens a source and counts its pages (a broken file counts one page).
pub fn open_source(src: &SourceFile) -> (OpenSource, u32) {
    if src.bytes.is_empty() {
        return (OpenSource::Broken("empty (zero-byte) file".into()), 1);
    }
    match src.kind {
        SourceKind::Image => match omr_imaging::tiff_pages(&src.bytes) {
            Some(t) if t.offsets.len() > 1 || t.broken.is_some() => {
                if t.offsets.is_empty() {
                    let why = t.broken.unwrap_or_default();
                    return (
                        OpenSource::Broken(format!("TIFF without a readable page: {why}")),
                        1,
                    );
                }
                let n = t.offsets.len() as u32 + u32::from(t.broken.is_some());
                (OpenSource::Tiff(Arc::new(t)), n)
            }
            _ => (OpenSource::Image, 1),
        },
        SourceKind::Pdf => match PdfDocument::open(src.bytes.clone(), ExtractOptions::default()) {
            Ok(doc) => {
                let n = doc.page_count() as u32;
                if n == 0 {
                    (OpenSource::Broken("PDF without pages".into()), 1)
                } else {
                    (OpenSource::Pdf(Arc::new(doc)), n)
                }
            }
            Err(omr_pdf::PdfError::PasswordRequired) => (
                OpenSource::Broken(
                    "encrypted PDF: a password is needed to open it (never guessed); save or \
                     scan it again without a password"
                        .into(),
                ),
                1,
            ),
            Err(e) => (OpenSource::Broken(e.to_string()), 1),
        },
    }
}

/// A decoded page before working-resolution conversion.
#[derive(Clone, Debug)]
pub struct DecodedPage {
    /// Gray image (upright as displayed).
    pub image: GrayImage,
    /// Capture classification.
    pub capture: CaptureKind,
    /// Resolution of `image` when known from the PDF placement.
    pub known_dpi: Option<u32>,
    /// Resolution of the original (PDF placement), for provenance.
    pub source_dpi: Option<u32>,
}

/// CAP-001 (BLOCKER, Page) for `page_id`: what failed, that the batch went on, and what to do.
pub fn cap001(page_id: &str, detail: &str) -> Exception {
    Exception::must("CAP-001", Severity::Blocker, Scope::Page)
        .with_target(Target {
            page: Some(page_id.to_string()),
            ..Target::default()
        })
        .with_detail(format!(
            "{detail}; this page is not graded, the rest of the batch is; {REMEDY_FILE}"
        ))
}

/// A PDF's own refusal (CAP-001/CAP-004 from `omr-pdf`) for `page_id`, naming the file and
/// what to do. A file without its `%%EOF` trailer was most likely cut short in transfer, which
/// the parser reports as a missing image.
fn pdf_refusal(src: &SourceFile, index: u32, page_id: &str, e: &Exception) -> Exception {
    let mut e = e.clone();
    e.target.page = Some(page_id.to_string());
    let tail = &src.bytes[src.bytes.len().saturating_sub(1024)..];
    let truncated = !tail.windows(5).any(|w| w == b"%%EOF");
    let remedy = if e.code == "CAP-004" {
        "scan the sheets again with JBIG2/MRC (\"compact PDF\") compression switched off"
    } else {
        REMEDY_FILE
    };
    e.detail = format!(
        "{} page {}: {}{}; {remedy}",
        src.name,
        index + 1,
        e.detail
            .trim_start_matches(&format!("page {}: ", index + 1)),
        if truncated {
            " (the file has no %%EOF trailer: it looks cut short)"
        } else {
            ""
        }
    );
    e
}

fn to_gray(g: omr_pdf::GrayImage8) -> GrayImage {
    let (w, h) = (g.width() as usize, g.height() as usize);
    GrayImage::from_raw(w, h, g.into_raw()).expect("consistent raster")
}

/// Decodes page `index` of an opened source (pure apart from the bytes in memory).
pub fn decode_page(
    src: &SourceFile,
    open: &OpenSource,
    index: u32,
    page_id: &str,
) -> Result<DecodedPage, Exception> {
    match open {
        OpenSource::Broken(why) => Err(cap001(page_id, &format!("{}: {why}", src.name))),
        OpenSource::Image => {
            let d = omr_imaging::decode(&src.bytes)
                .map_err(|e| cap001(page_id, &format!("{}: {e}", src.name)))?;
            // A phone photo (§8.10): a camera's EXIF exposure data.
            let camera = d.format == omr_imaging::SourceFormat::Jpeg
                && omr_imaging::jpeg_from_camera(&src.bytes);
            Ok(DecodedPage {
                image: d.image,
                capture: if camera {
                    CaptureKind::Camera
                } else {
                    d.capture
                },
                known_dpi: None,
                source_dpi: None,
            })
        }
        OpenSource::Tiff(t) => {
            let i = index as usize;
            if i >= t.offsets.len() {
                return Err(cap001(
                    page_id,
                    &format!(
                        "{}: pages after page {} cannot be read: {}",
                        src.name,
                        t.offsets.len(),
                        t.broken.as_deref().unwrap_or("damaged page chain")
                    ),
                ));
            }
            let d = omr_imaging::decode_tiff_page(&src.bytes, t, i, Default::default())
                .map_err(|e| cap001(page_id, &format!("{} page {}: {e}", src.name, i + 1)))?;
            Ok(DecodedPage {
                image: d.image,
                capture: d.capture,
                known_dpi: None,
                source_dpi: None,
            })
        }
        OpenSource::Pdf(doc) => match doc.extract_page(index as usize) {
            PageOutcome::Refused(r) => Err(pdf_refusal(src, index, page_id, &r.exception)),
            PageOutcome::Extracted(p) => {
                let src_dpi = p.nominal_dpi();
                let fail =
                    |e: String| cap001(page_id, &format!("{} page {}: {e}", src.name, index + 1));
                match &p.raster {
                    PageRaster::Bilevel(_) | PageRaster::Gray(_) => {
                        let bilevel = matches!(p.raster, PageRaster::Bilevel(_));
                        let g = p
                            .working_gray(WORKING_DPI)
                            .map_err(|e| fail(e.to_string()))?
                            .ok_or_else(|| fail("no raster".into()))?;
                        let image = to_gray(g);
                        let s = src_dpi.unwrap_or(WORKING_DPI);
                        let known = Some(s.min(WORKING_DPI));
                        let capture = if bilevel {
                            let f = (f64::from(s) / f64::from(WORKING_DPI)).round();
                            if f >= 2.0 {
                                CaptureKind::ReducedBitonal {
                                    factor: f.min(255.0) as u8,
                                }
                            } else {
                                CaptureKind::Bitonal
                            }
                        } else {
                            omr_imaging::classify_capture(&image)
                        };
                        Ok(DecodedPage {
                            image,
                            capture,
                            known_dpi: known,
                            source_dpi: src_dpi,
                        })
                    }
                    PageRaster::Jpeg(j) => {
                        let d = omr_imaging::decode(&j.data).map_err(|e| fail(e.to_string()))?;
                        let mut img = d.image;
                        if j.invert {
                            img = img.inverted();
                        }
                        let (w, h) = (img.width() as u32, img.height() as u32);
                        let g8 = omr_pdf::GrayImage8::from_raw(w, h, img.into_raw())
                            .ok_or_else(|| fail("JPEG size".into()))?;
                        let image = to_gray(g8.oriented(p.placement.orientation));
                        // A phone photo (§8.10): a colour JPEG placed below 200 ppi, or one
                        // carrying a camera's EXIF exposure data.
                        let camera = omr_imaging::photo_capture(j.components >= 3, src_dpi)
                            || omr_imaging::jpeg_from_camera(&j.data);
                        Ok(DecodedPage {
                            capture: if camera {
                                CaptureKind::Camera
                            } else {
                                omr_imaging::classify_capture(&image)
                            },
                            image,
                            known_dpi: src_dpi,
                            source_dpi: src_dpi,
                        })
                    }
                }
            }
        },
    }
}

/// Page identifier: the source's SHA-384 prefix and the 1-based page number (content-derived,
/// so it does not depend on the input order, §8.11).
pub fn page_id(sha384: &str, index: u32) -> String {
    format!("pg-{}-{:03}", &sha384[..16.min(sha384.len())], index + 1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// CR-20 (R10): every input refusal says what to do.
    #[test]
    fn input_refusals_say_what_to_do() {
        let dir = tempfile::tempdir().unwrap();
        let bmp = dir.path().join("scan.bmp");
        std::fs::write(&bmp, b"BM").unwrap();
        let empty = dir.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        for (input, remedy) in [
            (bmp, "save the scan as PDF or TIFF"),
            (empty, "check the folder path"),
            (dir.path().join("2200000017.pdf"), "check the path"),
        ] {
            let e = collect_paths(&[input]).unwrap_err().to_string();
            assert!(e.contains(remedy), "{e}");
            assert!(
                !e.contains("2200000017"),
                "the student number is masked: {e}"
            );
        }
    }

    /// A folder copied by a Mac holds a `._` companion beside every file and folder it copied:
    /// the scans are listed and the companions are not; other dot-files stay inputs.
    #[test]
    fn folders_leave_out_the_companions_a_mac_writes() {
        // the start of an AppleDouble header: magic number, version, filler
        let companion: &[u8] = b"\x00\x05\x16\x07\x00\x02\x00\x00Mac OS X        ";
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("scans");
        let day2 = root.join("day2");
        std::fs::create_dir_all(&day2).unwrap();
        for (f, bytes) in [
            (root.join("scan017.pdf"), &b"%PDF-1.7"[..]),
            (root.join("._scan017.pdf"), companion),
            (root.join("._day2"), companion),
            (day2.join("scan018.tif"), &b"II*\0"[..]),
            (day2.join("._scan018.tif"), companion),
            (root.join(".scan019.pdf"), &b"%PDF-1.7"[..]),
        ] {
            std::fs::write(f, bytes).unwrap();
        }
        assert_eq!(
            collect_paths(std::slice::from_ref(&root)).unwrap(),
            [
                root.join(".scan019.pdf"),
                day2.join("scan018.tif"),
                root.join("scan017.pdf"),
            ]
        );
        // a folder of companions alone holds no scan: the usual refusal, naming no companion
        let only = dir.path().join("only");
        std::fs::create_dir(&only).unwrap();
        std::fs::write(only.join("._scan020.pdf"), companion).unwrap();
        let e = collect_paths(&[only]).unwrap_err().to_string();
        assert!(e.contains("no input files") && !e.contains("._"), "{e}");
    }

    /// The root of a USB stick holds the folders a system keeps there: a Mac moves a deleted
    /// file to `.Trashes/<uid>/` (Linux to `.Trash-<uid>/files/`) under its own name, Windows to
    /// `$RECYCLE.BIN\<SID>\` as a `$R` copy beside a `$I` record, and a network share keeps Mac
    /// metadata in `.AppleDouble/` under each file's name. None of it is input, at any depth and
    /// in any case; other dot-files and ordinary subfolders are, and so is a hidden folder named
    /// directly.
    #[test]
    fn folders_leave_out_the_trash_and_system_folders_of_a_stick() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("stick");
        for f in [
            "scan017.pdf",
            ".scan019.pdf",
            "day2/scan018.tif",
            ".Trashes/501/scan021.pdf",
            ".Trash-1000/files/scan022.pdf",
            "$RECYCLE.BIN/S-1-5-21-1/$R1A2B3C.pdf",
            "$RECYCLE.BIN/S-1-5-21-1/$I1A2B3C.pdf",
            "day2/$Recycle.Bin/S-1-5-21-1/$R4D5E6F.tif",
            "RECYCLER/S-1-5-21-1/Dc1.pdf",
            "System Volume Information/x.png",
            ".AppleDouble/scan017.pdf",
            ".Spotlight-V100/x.png",
        ] {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"%PDF-1.7").unwrap();
        }
        assert_eq!(
            collect_paths(std::slice::from_ref(&root)).unwrap(),
            [
                root.join(".scan019.pdf"),
                root.join("day2").join("scan018.tif"),
                root.join("scan017.pdf"),
            ]
        );
        // a hidden folder named directly is walked, as a named file is taken as given
        let trash = root.join(".Trashes");
        assert_eq!(
            collect_paths(std::slice::from_ref(&trash)).unwrap(),
            [trash.join("501").join("scan021.pdf")]
        );
    }

    /// A folder of scans can hold files no run reads: a phone's HEIC photo, a BMP, a document.
    /// They are left out of the input files and listed, at any depth, so that a student missing
    /// from the run can be traced; the files a system keeps beside a user's (a Mac's `.DS_Store`
    /// and `._` companions, Windows' `Thumbs.db` and `desktop.ini`) and everything in a trash or
    /// system folder are left out unlisted.
    #[test]
    fn folders_list_the_files_of_other_types_they_leave_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("scans");
        for f in [
            "scan017.pdf",
            "photo.bmp",
            "IMG_0042.HEIC",
            "day2/scan018.tif",
            "day2/notes.docx",
            "._scan017.pdf",
            "._photo.bmp",
            ".DS_Store",
            "Thumbs.db",
            "day2/desktop.ini",
            "$RECYCLE.BIN/S-1-5-21-1/$R1A2B3C.bmp",
            ".Trashes/501/old.bmp",
        ] {
            let f = root.join(f);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"%PDF-1.7").unwrap();
        }
        let found = collect_inputs(std::slice::from_ref(&root)).unwrap();
        let scans = [
            root.join("day2").join("scan018.tif"),
            root.join("scan017.pdf"),
        ];
        assert_eq!(found.files, scans);
        assert_eq!(
            found.left_out,
            [
                root.join("IMG_0042.HEIC"),
                root.join("day2").join("notes.docx"),
                root.join("photo.bmp"),
            ]
        );
        assert!(found.unreadable.is_empty(), "{:?}", found.unreadable);
        assert_eq!(collect_paths(std::slice::from_ref(&root)).unwrap(), scans);
        // a folder of other files alone holds no scan: listed, and the usual refusal to run
        let only = dir.path().join("only");
        std::fs::create_dir(&only).unwrap();
        std::fs::write(only.join("photo.bmp"), b"BM").unwrap();
        let found = collect_inputs(std::slice::from_ref(&only)).unwrap();
        assert!(found.files.is_empty(), "{:?}", found.files);
        assert_eq!(found.left_out, [only.join("photo.bmp")]);
        let e = collect_paths(&[only]).unwrap_err().to_string();
        assert!(e.contains("no input files"), "{e}");
    }

    /// Takes away the right to list a folder until dropped: every permission on Unix, a deny
    /// entry for everyone on Windows. `None` where the folder can be listed even so (as root).
    pub(crate) struct Locked(PathBuf);

    impl Locked {
        pub(crate) fn new(dir: &Path) -> Option<Self> {
            let locked = Locked(dir.to_path_buf());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o000)).unwrap();
            }
            #[cfg(windows)]
            icacls(dir, &["/deny", "*S-1-1-0:(RD)"]);
            std::fs::read_dir(dir).is_err().then_some(locked)
        }
    }

    impl Drop for Locked {
        fn drop(&mut self) {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
            }
            #[cfg(windows)]
            icacls(&self.0, &["/remove:d", "*S-1-1-0"]);
        }
    }

    /// Changes the access rights of a folder with the system's own tool.
    #[cfg(windows)]
    fn icacls(dir: &Path, args: &[&str]) {
        let _ = std::process::Command::new("icacls")
            .arg(dir)
            .args(args)
            .output();
    }

    /// A folder this user may not open (its permissions, a share's access rights) is never taken
    /// for an empty one: below a named folder it is skipped and listed with why, in words, so
    /// that a run can go on without it and say so; named, it is refused with why and what to do.
    /// Neither says it with the system's error number.
    #[test]
    fn a_folder_that_cannot_be_read_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("scans");
        let day2 = root.join("day2");
        std::fs::create_dir_all(&day2).unwrap();
        std::fs::write(root.join("scan017.pdf"), b"%PDF-1.7").unwrap();
        std::fs::write(day2.join("scan018.pdf"), b"%PDF-1.7").unwrap();
        let Some(_locked) = Locked::new(&day2) else {
            eprintln!("skipped: this user lists a folder even without the right to (root)");
            return;
        };
        let found = collect_inputs(std::slice::from_ref(&root)).unwrap();
        assert_eq!(found.files, [root.join("scan017.pdf")]);
        match found.unreadable.as_slice() {
            [(folder, why)] => assert!(
                folder == &day2 && why == "Mizan is not allowed to use it",
                "{folder:?}: {why}"
            ),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            collect_paths(std::slice::from_ref(&root)).unwrap(),
            [root.join("scan017.pdf")]
        );
        let e = collect_paths(std::slice::from_ref(&day2)).unwrap_err();
        assert!(matches!(e, AppError::Input(_)), "{e}");
        let e = e.to_string();
        assert!(
            e.ends_with(&format!(
                "{}: this folder cannot be read (Mizan is not allowed to use it); allow access \
                 to it, or copy the scans to a folder you can open",
                day2.display()
            )),
            "{e}"
        );
    }

    /// A scan that cannot be read is said in words, as every file Mizan reads: a folder in its
    /// place is said as a folder on every system (Windows refuses to open it, other systems to
    /// read from it), never with the system's error number.
    #[test]
    fn a_scan_that_cannot_be_read_is_said_in_words() {
        let dir = tempfile::tempdir().unwrap();
        // named as a scan, and not empty: an empty folder can have no size, and then nothing is
        // read from it
        let folder = dir.path().join("scan017.pdf");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("scan018.pdf"), b"%PDF-1.7").unwrap();
        assert_eq!(
            SourceFile::read(&folder).unwrap_err(),
            "a folder, not a file"
        );
    }

    /// On Windows a scan another program holds open and shares with no one, as a scanner's
    /// software can while it writes the file, cannot be opened: why is said in the system's
    /// words, without its error number ("(os error 32)") and its full stop. Let go, it is read.
    #[cfg(windows)]
    #[test]
    fn a_scan_another_program_holds_open_is_said_in_the_systems_words() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let scan = dir.path().join("scan017.pdf");
        std::fs::write(&scan, b"%PDF-1.7").unwrap();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&scan)
            .unwrap();
        let e = SourceFile::read(&scan).unwrap_err();
        assert!(
            !e.is_empty() && !e.contains("(os error") && !e.ends_with('.'),
            "{e}"
        );
        drop(held);
        assert_eq!(SourceFile::read(&scan).unwrap().bytes.len(), 8);
    }
}
