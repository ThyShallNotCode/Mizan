//! The motion and pixel bench: the demo shell drawn by Slint's software renderer on a clock the
//! test sets. Time stands still until the test moves it ([`Stage::advance`]), so a test can stop
//! an animation part way, read the frame's pixels, and then let it end. Two rules of Slint's
//! animations matter here: the first value a property takes never animates, and a change starts
//! from the value last drawn or read. So a test draws a frame before the change it watches. The
//! pointer comes from the a11 helpers (`hover`, `press_on`, `leave`, …), which drive the stage
//! as they drive the testing backend.

#![allow(dead_code)]

use super::a11;
use i_slint_backend_testing::ElementHandle;
use shell_slint::backend::Backend;
use shell_slint::bind::Shell;
use shell_slint::demo::DemoBackend;
use shell_slint::screenshot;
use shell_slint::ui::{AppWindow, Theme};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// A colour as a frame holds it: red, green, blue.
pub type Rgb = (u8, u8, u8);

/// A theme colour as a frame holds it.
pub fn rgb(c: slint::Color) -> Rgb {
    (c.red(), c.green(), c.blue())
}

/// Whether `c` lies strictly between `from` and `to`, as a colour does part way through a fade:
/// on every channel within their range, and neither of them.
pub fn between(c: Rgb, from: Rgb, to: Rgb) -> bool {
    let within = |c: u8, a: u8, b: u8| a.min(b) <= c && c <= a.max(b);
    c != from
        && c != to
        && within(c.0, from.0, to.0)
        && within(c.1, from.1, to.1)
        && within(c.2, from.2, to.2)
}

/// The software renderer's platform, on the stage's clock.
struct Clock {
    window: Rc<MinimalSoftwareWindow>,
    now: Rc<Cell<Duration>>,
}

impl Platform for Clock {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.now.get()
    }
}

/// The demo shell on the stage.
pub struct Stage {
    pub ui: AppWindow,
    pub demo: Rc<RefCell<DemoBackend>>,
    pub shell: Rc<Shell>,
    window: Rc<MinimalSoftwareWindow>,
    now: Rc<Cell<Duration>>,
}

/// The demo shell on the stage, in a `width` × `height` window. With `motion`, animations take
/// the theme's durations; without it every duration is 0 ms, as in the screenshots. Slint keeps
/// one platform per thread: one stage per test (each test runs on a thread of its own), made
/// before any other window of that thread.
pub fn stage(width: u32, height: u32, motion: bool) -> Stage {
    let now = Rc::new(Cell::new(Duration::from_secs(10)));
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Clock {
        window: window.clone(),
        now: now.clone(),
    }))
    .expect("the stage's platform, the first of this thread");
    window.set_size(PhysicalSize::new(width, height));
    let ui = AppWindow::new().expect("window");
    ui.global::<Theme>().set_reduce_motion(!motion);
    let demo = Rc::new(RefCell::new(DemoBackend::new()));
    let dynamic: Rc<RefCell<dyn Backend>> = demo.clone();
    let shell = Shell::bind(&ui, dynamic);
    ui.show().expect("show");
    // the animations' clock starts at the stage's time
    slint::platform::update_timers_and_animations();
    Stage {
        ui,
        demo,
        shell,
        window,
        now,
    }
}

impl Stage {
    /// Moves the clock `ms` milliseconds on and lets the window catch up, as the event loop does
    /// between two frames: animations step, the timers due by then fire, change handlers run.
    pub fn advance(&self, ms: u64) {
        self.now.set(self.now.get() + Duration::from_millis(ms));
        slint::platform::update_timers_and_animations();
    }

    /// Gives the window a new size and lets it settle: the screens lay themselves out for it.
    pub fn resize(&self, width: u32, height: u32) {
        self.window.set_size(PhysicalSize::new(width, height));
        a11::settle();
    }

    /// Draws the window as it stands at the clock's time.
    pub fn frame(&self) -> Frame {
        let size = self.window.size();
        Frame {
            px: screenshot::capture(&self.window),
            width: size.width,
            height: size.height,
        }
    }
}

/// One drawn frame.
pub struct Frame {
    px: Vec<Rgb8Pixel>,
    pub width: u32,
    pub height: u32,
}

impl Frame {
    /// The colour at a window position in logical pixels (the stage draws at scale 1).
    pub fn at(&self, x: f32, y: f32) -> Rgb {
        let (col, row) = (x.floor(), y.floor());
        assert!(
            col >= 0.0 && row >= 0.0 && col < self.width as f32 && row < self.height as f32,
            "({x}, {y}) lies outside the {}x{} frame",
            self.width,
            self.height
        );
        let p = self.px[row as usize * self.width as usize + col as usize];
        (p.r, p.g, p.b)
    }

    /// The colour `dx` pixels in from `e`'s left edge, at its mid-height, with `e` measured now:
    /// a control's fill a few pixels in, or, with `dx` negative, what shows behind it a few
    /// pixels left of it.
    pub fn inset(&self, e: &ElementHandle, dx: f32) -> Rgb {
        a11::settle();
        let (p, s) = (e.absolute_position(), e.size());
        self.at(p.x + dx, p.y + s.height / 2.0)
    }

    /// The smallest box that holds every pixel where `other` differs, as (left, top, right,
    /// bottom) with the right and bottom edges outside it, or `None` when the frames are alike.
    pub fn changed(&self, other: &Frame) -> Option<(u32, u32, u32, u32)> {
        assert_eq!(
            (self.width, self.height),
            (other.width, other.height),
            "frames of one size"
        );
        let mut found: Option<(u32, u32, u32, u32)> = None;
        for (i, (a, b)) in self.px.iter().zip(&other.px).enumerate() {
            if a == b {
                continue;
            }
            let x = (i % self.width as usize) as u32;
            let y = (i / self.width as usize) as u32;
            found = Some(match found {
                None => (x, y, x + 1, y + 1),
                Some((left, top, right, bottom)) => {
                    (left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1))
                }
            });
        }
        found
    }
}
