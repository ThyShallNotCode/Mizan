//! Runs the tests of `examples/brand_icons.rs`, the generator of the app icon files: the `.icns`
//! layout, the macOS icon grid, and that the committed `packaging/macos/Mizan.icns` is what the
//! generator draws. Cargo builds examples under `cargo test` but does not run their tests, so this
//! test crate includes the example as a module.

#[allow(dead_code)] // `main` and the Windows and Linux writers, which only the example runs
#[path = "../examples/brand_icons.rs"]
mod brand_icons;
