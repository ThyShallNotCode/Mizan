//! Renders the app icon from its vector sources: the Windows `.ico` embedded by `omr-winres`, the
//! PNGs the Linux package installs and the `Mizan.icns` the macOS app bundle carries.
//!
//! ```text
//! cargo run -p shell-slint --example brand_icons
//! ```
//!
//! Windows and Linux: 16-40 px come from the pixel-fitted drawings in
//! `ui/assets/brand/icon-<n>.svg`, 48 px and up from `ui/assets/icon.svg`. The `.ico` sizes are the
//! ones Windows asks for at 100-200 % scaling (title bar, taskbar, Start, Explorer); 64 px and up
//! are stored as PNG, the rest as 32-bit DIBs.
//!
//! macOS (`packaging/macos/Mizan.icns`): every image puts the plate on the macOS 11 icon grid, so
//! the icon sits level with the other apps in the Dock and the Finder. On the 1024 px canvas the
//! plate is a centred 824 px rounded square with a 100 px transparent margin; the smaller sizes
//! keep those proportions in whole pixels. 16 and 32 px come from drawings fitted to that grid,
//! `ui/assets/brand/icon-mac-<n>.svg`; 64 px and up place the plate of `icon.svg` on it. The 16 and
//! 32 px images at 1x are ARGB, in `ic04` and `ic05`, as Apple's `iconutil` writes them; the rest
//! are PNG. macOS draws a PNG in a small 1x slot (those two, or the older `icp4` and `icp5`)
//! scrambled when the file is an app's icon, for example in Finder lists and Spotlight, though the
//! `.icns` file on its own looks right.
//!
//! `tests/brand_icons.rs` runs the tests at the end of this file: the `.icns` layout and its
//! run-length code, the grid, and that the committed `Mizan.icns` is what this example draws.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use tiny_skia::{ColorU8, Pixmap, Transform};

const ICO_SIZES: [u32; 15] = [16, 20, 24, 30, 32, 36, 40, 48, 60, 64, 72, 80, 96, 128, 256];
const SMALL: [u32; 7] = [16, 20, 24, 30, 32, 36, 40];
const LINUX_SIZES: [u32; 2] = [256, 512];

/// The images of `Mizan.icns`: each entry's type and the side of its image in pixels. A 2x type
/// holds an image of twice its point size, so 32, 256 and 512 px each appear twice.
const ICNS_ENTRIES: [([u8; 4], u32); 10] = [
    (*b"ic04", 16), // ARGB
    (*b"ic05", 32), // ARGB
    (*b"ic11", 32), // 16 pt at 2x
    (*b"ic12", 64), // 32 pt at 2x
    (*b"ic07", 128),
    (*b"ic13", 256), // 128 pt at 2x
    (*b"ic08", 256),
    (*b"ic14", 512), // 256 pt at 2x
    (*b"ic09", 512),
    (*b"ic10", 1024), // 512 pt at 2x
];
/// The types of [`ICNS_ENTRIES`] that hold an [`argb`] image rather than a PNG: 16 and 32 pt at
/// 1x (see the top of this file).
const ARGB_TYPES: [[u8; 4]; 2] = [*b"ic04", *b"ic05"];
/// The macOS sizes drawn from `brand/icon-mac-<n>.svg`.
const MAC_SMALL: [u32; 2] = [16, 32];
/// The plate of `icon.svg`: from 20 to 492 of its 512 units, on both axes.
const PLATE_AT: f32 = 20.0;
const PLATE: f32 = 472.0;

fn load(svg: &Path) -> usvg::Tree {
    let data = fs::read(svg).unwrap_or_else(|e| panic!("{}: {e}", svg.display()));
    usvg::Tree::from_data(&data, &usvg::Options::default())
        .unwrap_or_else(|e| panic!("{}: {e}", svg.display()))
}

fn draw(tree: &usvg::Tree, size: u32, transform: Transform) -> Pixmap {
    let mut pixmap = Pixmap::new(size, size).expect("pixmap");
    resvg::render(tree, transform, &mut pixmap.as_mut());
    pixmap
}

/// `svg` scaled to fill a `size` px square.
fn render(svg: &Path, size: u32) -> Pixmap {
    let tree = load(svg);
    let scale = size as f32 / tree.size().width();
    draw(&tree, size, Transform::from_scale(scale, scale))
}

/// The transparent margin around the plate on the macOS 11 icon grid: 100 of 1024 px, rounded
/// down to whole pixels at the smaller sizes (16 px: 1, 32: 3, 64: 6, 128: 12, 256: 25, 512: 50).
fn mac_margin(size: u32) -> u32 {
    size * 100 / 1024
}

/// One image of the macOS icon, `size` px square: the plate on the macOS 11 grid.
fn mac_icon(assets: &Path, size: u32) -> Pixmap {
    if MAC_SMALL.contains(&size) {
        return render(&assets.join(format!("brand/icon-mac-{size}.svg")), size);
    }
    let margin = mac_margin(size);
    let scale = (size - 2 * margin) as f32 / PLATE;
    let shift = margin as f32 - PLATE_AT * scale;
    let mut p = draw(
        &load(&assets.join("icon.svg")),
        size,
        Transform::from_row(scale, 0.0, 0.0, scale, shift, shift),
    );
    // At 64 px the plate's border is thinner than a pixel, and resvg draws a stroke that thin as
    // a faint one-pixel line, which reaches past the plate's edge: keep the margin transparent.
    let inside = margin..size - margin;
    for (i, px) in (0u32..).zip(p.pixels_mut()) {
        if !inside.contains(&(i % size)) || !inside.contains(&(i / size)) {
            *px = tiny_skia::PremultipliedColorU8::TRANSPARENT;
        }
    }
    p
}

/// A 32-bit BGRA DIB with an all-zero AND mask (the alpha channel carries transparency).
fn dib(p: &Pixmap) -> Vec<u8> {
    let (w, h) = (p.width(), p.height());
    let mut out = Vec::new();
    for v in [40u32, w, 2 * h] {
        out.extend(v.to_le_bytes()); // biSize, biWidth, biHeight (image + mask)
    }
    out.extend(1u16.to_le_bytes()); // planes
    out.extend(32u16.to_le_bytes()); // bit count
    out.extend([0u8; 24]); // BI_RGB, no size or resolution, no palette
    for y in (0..h).rev() {
        for x in 0..w {
            let c = p.pixel(x, y).expect("pixel").demultiply();
            out.extend([c.blue(), c.green(), c.red(), c.alpha()]);
        }
    }
    let mask_row = w.div_ceil(32) * 4;
    out.extend(vec![0u8; (mask_row * h) as usize]);
    out
}

fn ico(images: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [0u16, 1, images.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in images {
        let w = if *size >= 256 { 0 } else { *size as u8 };
        out.extend([w, w, 0, 0]);
        out.extend(1u16.to_le_bytes()); // planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in images {
        out.extend(data);
    }
    out
}

/// An Apple icon file: the magic `icns` and the length of the file, then each entry: its type, its
/// length (counting this 8-byte header) and its data. Lengths are big-endian.
fn icns(entries: &[([u8; 4], &[u8])]) -> Vec<u8> {
    let length = |n: usize| {
        u32::try_from(n)
            .expect("an .icns file stays below 4 GiB")
            .to_be_bytes()
    };
    let total = 8 + entries
        .iter()
        .map(|(_, data)| 8 + data.len())
        .sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend(b"icns");
    out.extend(length(total));
    for (kind, data) in entries {
        out.extend(kind);
        out.extend(length(8 + data.len()));
        out.extend(*data);
    }
    out
}

/// One plane of an image in the run-length code of `.icns` files, a kind of PackBits: a control
/// byte n below 128 is followed by n + 1 bytes taken as they are; n from 128 up repeats the one
/// byte after it n - 125 times (3 to 130). Runs of one or two bytes go with the bytes taken as
/// they are.
fn icns_rle(plane: &[u8]) -> Vec<u8> {
    fn as_they_are(out: &mut Vec<u8>, bytes: &[u8]) {
        for chunk in bytes.chunks(128) {
            out.push((chunk.len() - 1) as u8); // 0 to 127
            out.extend(chunk);
        }
    }
    let mut out = Vec::new();
    let (mut from, mut at) = (0, 0);
    while at < plane.len() {
        let byte = plane[at];
        let run = plane[at..]
            .iter()
            .take(130)
            .take_while(|&&b| b == byte)
            .count();
        if run >= 3 {
            as_they_are(&mut out, &plane[from..at]);
            out.extend([(run + 125) as u8, byte]); // 128 to 255
            from = at + run;
        }
        at += run;
    }
    as_they_are(&mut out, &plane[from..]);
    out
}

/// An image as `ic04` and `ic05` hold it: the bytes `ARGB`, then its alpha, red, green and blue
/// planes, each in [`icns_rle`] code of its own, in straight values (not premultiplied by alpha).
/// One spare byte, 0, ends it: macOS reads the last value of the blue plane as 0 otherwise.
fn argb(p: &Pixmap) -> Vec<u8> {
    let pixels: Vec<ColorU8> = p.pixels().iter().map(|c| c.demultiply()).collect();
    let mut out = b"ARGB".to_vec();
    for value in [ColorU8::alpha, ColorU8::red, ColorU8::green, ColorU8::blue] {
        let plane: Vec<u8> = pixels.iter().map(|&c| value(c)).collect();
        out.extend(icns_rle(&plane));
    }
    out.push(0);
    out
}

/// `Mizan.icns`: the entries of [`ICNS_ENTRIES`], each size drawn once and encoded once in each
/// format its types need.
fn mac_icns(assets: &Path) -> Vec<u8> {
    let mut images = BTreeMap::new();
    let mut encoded = BTreeMap::new();
    for (kind, size) in ICNS_ENTRIES {
        let image = images.entry(size).or_insert_with(|| mac_icon(assets, size));
        let as_argb = ARGB_TYPES.contains(&kind);
        encoded.entry((size, as_argb)).or_insert_with(|| {
            if as_argb {
                argb(image)
            } else {
                image.encode_png().expect("png")
            }
        });
    }
    let entries: Vec<([u8; 4], &[u8])> = ICNS_ENTRIES
        .iter()
        .map(|(kind, size)| {
            let data = &encoded[&(*size, ARGB_TYPES.contains(kind))];
            (*kind, data.as_slice())
        })
        .collect();
    icns(&entries)
}

fn main() {
    let crate_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let assets = crate_dir.join("ui/assets");
    let images: Vec<(u32, Vec<u8>)> = ICO_SIZES
        .iter()
        .map(|&s| {
            let svg = if SMALL.contains(&s) {
                assets.join(format!("brand/icon-{s}.svg"))
            } else {
                assets.join("icon.svg")
            };
            let p = render(&svg, s);
            let data = if s >= 64 {
                p.encode_png().expect("png")
            } else {
                dib(&p)
            };
            (s, data)
        })
        .collect();
    let ico_path = crate_dir.join("../omr-winres/assets/mizan.ico");
    fs::write(&ico_path, ico(&images)).expect("write mizan.ico");
    println!("{} ({} sizes)", ico_path.display(), images.len());
    for s in LINUX_SIZES {
        let out = assets.join(format!("brand/mizan-{s}.png"));
        let png = render(&assets.join("icon.svg"), s)
            .encode_png()
            .expect("png");
        fs::write(&out, png).expect("write png");
        println!("{}", out.display());
    }
    let icns_path = crate_dir.join("../../packaging/macos/Mizan.icns");
    fs::write(&icns_path, mac_icns(&assets)).expect("write Mizan.icns");
    println!("{} ({} images)", icns_path.display(), ICNS_ENTRIES.len());
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn be32(b: &[u8], at: usize) -> u32 {
        u32::from_be_bytes(b[at..at + 4].try_into().expect("4 bytes"))
    }

    fn assets() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/assets")
    }

    /// `Mizan.icns` as `main` writes it, drawn once for all the tests.
    fn drawn() -> &'static [u8] {
        static DRAWN: OnceLock<Vec<u8>> = OnceLock::new();
        DRAWN.get_or_init(|| mac_icns(&assets()))
    }

    /// The entries of an `.icns` file, checked on the way: the magic, the file length in the
    /// header, and entry lengths that cover the rest of the file exactly.
    fn entries(file: &[u8]) -> Vec<([u8; 4], &[u8])> {
        assert_eq!(&file[..4], b"icns", "magic");
        assert_eq!(be32(file, 4) as usize, file.len(), "the file length");
        let mut out = Vec::new();
        let mut at = 8;
        while at < file.len() {
            assert!(at + 8 <= file.len(), "a cut entry header at byte {at}");
            let length = be32(file, at + 4) as usize;
            assert!(
                (8..=file.len() - at).contains(&length),
                "the entry at byte {at} claims {length} bytes"
            );
            let kind = file[at..at + 4].try_into().expect("4 bytes");
            out.push((kind, &file[at + 8..at + length]));
            at += length;
        }
        out
    }

    /// The committed `packaging/macos/Mizan.icns`.
    fn committed() -> Vec<u8> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packaging/macos/Mizan.icns");
        fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

    /// The width, height, bit depth and colour type of a whole PNG: the signature, IHDR first and
    /// IEND last (so the entry length around it is exact).
    fn png_header(png: &[u8]) -> (u32, u32, u8, u8) {
        assert_eq!(&png[..8], PNG_SIGNATURE, "PNG signature");
        assert_eq!(&png[8..16], b"\0\0\0\x0dIHDR", "IHDR first");
        assert!(
            png.ends_with(b"\0\0\0\0IEND\xae\x42\x60\x82"),
            "IEND ends the entry"
        );
        (be32(png, 16), be32(png, 20), png[24], png[25])
    }

    /// `n` bytes unpacked from the [`icns_rle`] code at the start of `code`, and how many bytes of
    /// `code` they took. No run may reach past the `n` bytes.
    fn unrle(code: &[u8], n: usize) -> (Vec<u8>, usize) {
        let mut out = Vec::with_capacity(n);
        let mut at = 0;
        while out.len() < n {
            let control = usize::from(*code.get(at).expect("the code ends early"));
            if control < 128 {
                let bytes = code.get(at + 1..at + 2 + control);
                out.extend(bytes.expect("the code ends early"));
                at += 2 + control;
            } else {
                let byte = *code.get(at + 1).expect("the code ends early");
                out.extend(std::iter::repeat_n(byte, control - 125));
                at += 2;
            }
        }
        assert_eq!(out.len(), n, "a run reaches past the end of its plane");
        (out, at)
    }

    /// The straight pixels of an [`argb`] image `size` px square, and the bytes after its planes.
    fn unargb(data: &[u8], size: u32) -> (Vec<ColorU8>, &[u8]) {
        let n = (size * size) as usize;
        let mut rest = data.strip_prefix(b"ARGB").expect("the ARGB header");
        let [a, r, g, b]: [Vec<u8>; 4] = std::array::from_fn(|_| {
            let (plane, used) = unrle(rest, n);
            rest = &rest[used..];
            plane
        });
        let pixels = (0..n)
            .map(|i| ColorU8::from_rgba(r[i], g[i], b[i], a[i]))
            .collect();
        (pixels, rest)
    }

    /// The image of an entry of [`ICNS_ENTRIES`], `size` px square, premultiplied as it is drawn.
    fn image(kind: [u8; 4], data: &[u8], size: u32) -> Pixmap {
        if !ARGB_TYPES.contains(&kind) {
            return Pixmap::decode_png(data).expect("decode");
        }
        let mut p = Pixmap::new(size, size).expect("pixmap");
        for (px, c) in p.pixels_mut().iter_mut().zip(unargb(data, size).0) {
            *px = c.premultiply();
        }
        p
    }

    /// The types in the order of [`ICNS_ENTRIES`], each holding an image of its size: ARGB with
    /// the spare byte for [`ARGB_TYPES`], an 8-bit RGBA PNG for the others.
    fn check_entries(file: &[u8]) {
        let found = entries(file);
        let kinds: Vec<_> = found
            .iter()
            .map(|(k, _)| String::from_utf8_lossy(k))
            .collect();
        let expected: Vec<_> = ICNS_ENTRIES
            .iter()
            .map(|(k, _)| String::from_utf8_lossy(k))
            .collect();
        assert_eq!(kinds, expected, "entry types");
        for ((kind, data), (_, size)) in found.iter().zip(ICNS_ENTRIES) {
            let name = String::from_utf8_lossy(kind);
            if ARGB_TYPES.contains(kind) {
                let (_, rest) = unargb(data, size);
                assert_eq!(rest, [0u8].as_slice(), "{name}: the spare byte ends it");
            } else {
                let header = png_header(data);
                assert_eq!(header, (size, size, 8, 6), "{name}: {size} px RGBA");
            }
        }
    }

    #[test]
    fn icns_is_the_magic_and_length_then_typed_entries() {
        let file = icns(&[(*b"ic04", &[1, 2, 3]), (*b"ic10", &[4, 5, 6, 7, 8])]);
        let expected: [&[u8]; 8] = [
            b"icns",
            &[0, 0, 0, 32], // 8 + 11 + 13
            b"ic04",
            &[0, 0, 0, 11], // 8 + 3
            &[1, 2, 3],
            b"ic10",
            &[0, 0, 0, 13], // 8 + 5
            &[4, 5, 6, 7, 8],
        ];
        assert_eq!(file, expected.concat());
        assert_eq!(icns(&[]), b"icns\0\0\0\x08");
    }

    /// Runs of 3 to 130 bytes become a control byte and the byte, a longer run is split, and
    /// shorter runs go with the bytes taken as they are, at most 128 to a control byte. Every
    /// plane unpacks to itself.
    #[test]
    fn the_icns_run_length_code_round_trips() {
        let cases: [(Vec<u8>, Vec<u8>); 8] = [
            (vec![], vec![]),
            (vec![7], vec![0, 7]),
            (vec![7, 7], vec![1, 7, 7]),
            (vec![7; 3], vec![128, 7]),
            (vec![7; 130], vec![255, 7]),
            (vec![7; 131], vec![255, 7, 0, 7]),
            (vec![1, 2, 2, 3, 3, 3, 4], vec![2, 1, 2, 2, 128, 3, 0, 4]),
            (
                (0..=128).collect(),
                [vec![127], (0..=127).collect(), vec![0, 128]].concat(),
            ),
        ];
        for (plane, code) in cases {
            assert_eq!(icns_rle(&plane), code, "{plane:?}");
            assert_eq!(unrle(&code, plane.len()), (plane, code.len()));
        }
        let plane: Vec<u8> = (0..2000u32)
            .map(|i| if i % 300 < 140 { 9 } else { (i * 7 % 5) as u8 })
            .collect();
        let code = icns_rle(&plane);
        assert_eq!(unrle(&code, plane.len()), (plane, code.len()));
    }

    #[test]
    fn every_icns_entry_is_an_image_of_its_types_size() {
        check_entries(drawn());
    }

    /// The 16 and 32 pt images at 1x are ARGB in `ic04` and `ic05`, and no small 1x slot holds a
    /// PNG, in the drawing and in the committed file: macOS draws a PNG there scrambled when the
    /// file is an app's icon. Unpacked, the drawn ones are this example's drawings, in straight
    /// values (the committed file's pixels: `the_committed_icns_is_what_the_example_draws`).
    #[test]
    fn the_small_1x_images_are_argb_not_png() {
        let committed = committed();
        let files = [
            (drawn(), "drawn", true),
            (&committed[..], "committed", false),
        ];
        for (file, which, compare_pixels) in files {
            let found = entries(file);
            for (kind, data) in &found {
                let name = String::from_utf8_lossy(kind);
                if [*b"icp4", *b"icp5", *b"ic04", *b"ic05"].contains(kind) {
                    assert!(!data.starts_with(PNG_SIGNATURE), "{which}: a PNG in {name}");
                }
            }
            for (kind, size) in [(*b"ic04", 16), (*b"ic05", 32)] {
                let name = String::from_utf8_lossy(&kind);
                let data = found.iter().find(|(k, _)| *k == kind).map(|(_, d)| *d);
                let data = data.unwrap_or_else(|| panic!("{which}: no {name}"));
                assert!(data.starts_with(b"ARGB"), "{which}: {name} is not ARGB");
                let (pixels, rest) = unargb(data, size);
                assert_eq!(
                    rest,
                    [0u8].as_slice(),
                    "{which}: {name} ends in the spare byte"
                );
                if compare_pixels {
                    let p = mac_icon(&assets(), size);
                    let straight: Vec<ColorU8> =
                        p.pixels().iter().map(|c| c.demultiply()).collect();
                    assert!(pixels == straight, "{name}: not the {size} px drawing");
                }
            }
        }
    }

    /// Each image leaves the transparent margin of the macOS 11 grid and fills the rounded plate
    /// inside it: its drawn pixels span exactly the plate, whose straight edges are opaque and whose
    /// corners are cut.
    #[test]
    fn every_icns_image_sits_on_the_macos_grid() {
        for ((kind, data), (_, size)) in entries(drawn()).into_iter().zip(ICNS_ENTRIES) {
            let p = image(kind, data, size);
            let m = mac_margin(size);
            let alpha = |x: u32, y: u32| p.pixel(x, y).expect("pixel").alpha();
            let (mut x0, mut y0, mut x1, mut y1) = (size, size, 0, 0);
            for y in 0..size {
                for x in 0..size {
                    if alpha(x, y) > 0 {
                        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                    }
                }
            }
            let name = String::from_utf8_lossy(&kind);
            let plate = (m, m, size - m, size - m);
            assert_eq!(
                (x0, y0, x1, y1),
                plate,
                "{name}: the plate within {m} px margins"
            );
            let mid = size / 2;
            for (x, y) in [(mid, m), (mid, size - m - 1), (m, mid), (size - m - 1, mid)] {
                assert_eq!(alpha(x, y), 255, "{name}: the plate's edge at {x},{y}");
            }
            assert!(alpha(m, m) < 128, "{name}: a rounded corner");
        }
    }

    /// The committed `packaging/macos/Mizan.icns` is what `main` writes today. Rendering on another
    /// processor may round a few edge pixels differently, so the images are compared pixel by
    /// pixel within 2 levels per channel (premultiplied), with at most one pixel in a thousand
    /// further off, rather than byte for byte.
    #[test]
    fn the_committed_icns_is_what_the_example_draws() {
        let committed = committed();
        check_entries(&committed);
        let stale = "packaging/macos/Mizan.icns is out of date: run \
                     `cargo run -p shell-slint --example brand_icons`";
        let pairs = entries(&committed).into_iter().zip(entries(drawn()));
        for (((kind, old), (_, new)), (_, size)) in pairs.zip(ICNS_ENTRIES) {
            let (old, new) = (image(kind, old, size), image(kind, new, size));
            let far = old
                .data()
                .chunks(4)
                .zip(new.data().chunks(4))
                .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 2))
                .count();
            let pixels = (new.width() * new.height()) as usize;
            let name = String::from_utf8_lossy(&kind);
            assert!(
                far * 1000 <= pixels,
                "{stale} ({name}: {far} of {pixels} pixels differ by more than 2 levels)"
            );
        }
    }

    /// Apple's `iconutil`, packing this file's images, also stores the 16 and 32 pt images at 1x
    /// as ARGB in `ic04` and `ic05`, and nothing in `icp4` or `icp5`; its planes unpack with
    /// [`unrle`] to the same alpha as this file's. Only a Mac has `iconutil`.
    #[test]
    #[cfg_attr(not(target_os = "macos"), ignore = "needs the iconutil of macOS")]
    fn apples_iconutil_stores_the_small_images_as_this_file_does() {
        if !cfg!(target_os = "macos") {
            return;
        }
        let drawn_entries = entries(drawn());
        let ours = |kind: [u8; 4]| {
            let found = drawn_entries.iter().find(|(k, _)| *k == kind);
            found.map(|(_, d)| *d).expect("a type of ICNS_ENTRIES")
        };
        // An iconset as Apple's tool takes it: icon_<points>x<points>[@2x].png.
        let dir = tempfile::tempdir().expect("a temporary folder");
        let set = dir.path().join("Mizan.iconset");
        fs::create_dir(&set).expect("the iconset folder");
        for (name, kind) in [
            ("16x16", *b"ic04"),
            ("32x32", *b"ic05"),
            ("16x16@2x", *b"ic11"),
            ("32x32@2x", *b"ic12"),
            ("128x128", *b"ic07"),
            ("128x128@2x", *b"ic13"),
            ("256x256", *b"ic08"),
            ("256x256@2x", *b"ic14"),
            ("512x512", *b"ic09"),
            ("512x512@2x", *b"ic10"),
        ] {
            let size = ICNS_ENTRIES
                .iter()
                .find(|(k, _)| *k == kind)
                .expect("a type")
                .1;
            let png = image(kind, ours(kind), size).encode_png().expect("png");
            fs::write(set.join(format!("icon_{name}.png")), png).expect("write the iconset");
        }
        let packed = dir.path().join("Apple.icns");
        let status = std::process::Command::new("iconutil")
            .args(["-c", "icns", "-o"])
            .arg(&packed)
            .arg(&set)
            .status()
            .expect("run iconutil");
        assert!(status.success(), "iconutil: {status}");
        let apple = fs::read(&packed).expect("the file iconutil wrote");
        let theirs = entries(&apple);
        let listed: Vec<_> = theirs
            .iter()
            .map(|(k, d)| (String::from_utf8_lossy(k), d.len()))
            .collect();
        let small_png = theirs.iter().any(|(k, _)| [*b"icp4", *b"icp5"].contains(k));
        assert!(!small_png, "iconutil wrote icp4 or icp5: {listed:?}");
        for (kind, size) in [(*b"ic04", 16), (*b"ic05", 32)] {
            let name = String::from_utf8_lossy(&kind);
            let data = theirs.iter().find(|(k, _)| *k == kind).map(|(_, d)| *d);
            let data = data.unwrap_or_else(|| panic!("iconutil wrote no {name}: {listed:?}"));
            let code = data.strip_prefix(b"ARGB");
            let code = code.unwrap_or_else(|| panic!("iconutil's {name} is not ARGB"));
            // The four planes as one stream, in case Apple's runs cross from one into the next.
            let n = (size * size) as usize;
            let (planes, _) = unrle(code, 4 * n);
            let (mine, _) = unargb(ours(kind), size);
            let off = planes[..n]
                .iter()
                .zip(&mine)
                .filter(|(a, b)| a.abs_diff(b.alpha()) > 1)
                .count();
            assert_eq!(
                off, 0,
                "{name}: iconutil's alpha plane differs from this file's"
            );
        }
    }
}
