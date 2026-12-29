//! Drawing on the image open in the viewer: the marks, and the copy of the image with them on it.
//!
//! Marks are kept in the image's own pixels. The viewer paints them ([`Ink::paint`]) and the copy
//! is rasterized ([`flatten`]) from the same lines, so what is drawn is what the copy shows.

use std::cell::{Ref, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use rune::{Color, LineCap, LiveRev, Shape, Waker};

/// What a drag on the image draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Pen,
    Arrow,
    Box,
}

impl Tool {
    pub(crate) const ALL: [Tool; 3] = [Tool::Pen, Tool::Arrow, Tool::Box];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Pen => "Pen",
            Self::Arrow => "Arrow",
            Self::Box => "Box",
        }
    }
}

/// The six colours of the mobile apps' Draw on Image.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hue {
    Red,
    Yellow,
    Green,
    Blue,
    Black,
    White,
}

impl Hue {
    pub(crate) const ALL: [Hue; 6] = [Hue::Red, Hue::Yellow, Hue::Green, Hue::Blue, Hue::Black, Hue::White];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Red => "Red",
            Self::Yellow => "Yellow",
            Self::Green => "Green",
            Self::Blue => "Blue",
            Self::Black => "Black",
            Self::White => "White",
        }
    }

    fn rgb(self) -> [u8; 3] {
        match self {
            Self::Red => [0xff, 0x3b, 0x30],
            Self::Yellow => [0xff, 0xcc, 0x00],
            Self::Green => [0x34, 0xc7, 0x59],
            Self::Blue => [0x00, 0x7a, 0xff],
            Self::Black => [0x00, 0x00, 0x00],
            Self::White => [0xff, 0xff, 0xff],
        }
    }

    pub(crate) fn color(self) -> Color {
        let [r, g, b] = self.rgb();
        Color::srgb_u8(r, g, b)
    }
}

/// One finished (or, while the pointer is down, growing) mark. An arrow and a box keep only where
/// the drag began and where it is.
#[derive(Clone, Debug)]
pub(crate) struct Mark {
    tool: Tool,
    hue: Hue,
    points: Vec<[f32; 2]>,
}

/// A polyline of a mark; `closed` joins its last point to its first.
struct Line {
    points: Vec<[f32; 2]>,
    closed: bool,
}

impl Mark {
    fn new(tool: Tool, hue: Hue, at: [f32; 2]) -> Self {
        Self { tool, hue, points: vec![at] }
    }

    fn extend(&mut self, at: [f32; 2]) {
        match self.tool {
            Tool::Pen => {
                if self.points.last() != Some(&at) {
                    self.points.push(at);
                }
            }
            Tool::Arrow | Tool::Box => {
                self.points.truncate(1);
                self.points.push(at);
            }
        }
    }

    /// A press without a drag leaves a dot with the pen, and nothing with an arrow or a box.
    fn keeps(&self, pen: f32) -> bool {
        match self.tool {
            Tool::Pen => true,
            Tool::Arrow | Tool::Box => {
                let (a, b) = self.ends();
                (b[0] - a[0]).hypot(b[1] - a[1]) >= pen
            }
        }
    }

    fn ends(&self) -> ([f32; 2], [f32; 2]) {
        let a = self.points[0];
        (a, self.points.last().copied().unwrap_or(a))
    }

    fn lines(&self, pen: f32) -> Vec<Line> {
        let (a, b) = self.ends();
        match self.tool {
            Tool::Pen => {
                let mut points = self.points.clone();
                if points.len() == 1 {
                    points.push([a[0] + 0.01, a[1]]);
                }
                vec![Line { points, closed: false }]
            }
            Tool::Box => vec![Line { points: vec![a, [b[0], a[1]], b, [a[0], b[1]]], closed: true }],
            Tool::Arrow => {
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let len = dx.hypot(dy);
                if len <= f32::EPSILON {
                    return Vec::new();
                }
                let head = (pen * 5.0).min(len * 0.6);
                let back = |turn: f32| {
                    let (sin, cos) = turn.sin_cos();
                    let (ux, uy) = (-dx / len, -dy / len);
                    [b[0] + head * (ux * cos - uy * sin), b[1] + head * (ux * sin + uy * cos)]
                };
                let turn = 0.5;
                vec![
                    Line { points: vec![a, b], closed: false },
                    Line { points: vec![back(turn), b, back(-turn)], closed: false },
                ]
            }
        }
    }
}

/// How wide a mark is on an image of `size` pixels: 1% of its short side, as on mobile, and no
/// thinner than a long strip needs to show it once fitted.
fn pen_width([w, h]: [f32; 2]) -> f32 {
    (w.min(h) * 0.01).max(w.max(h) * 0.003).max(2.0)
}

/// The marks and the one being drawn. The painted layer reads them itself, so a drag repaints
/// that layer alone and never builds the app's view again.
pub(crate) struct Ink {
    size: [f32; 2],
    marks: RefCell<Vec<Mark>>,
    draft: RefCell<Option<Mark>>,
    pub(crate) rev: LiveRev,
}

impl Ink {
    fn new(size: [f32; 2]) -> Rc<Self> {
        Rc::new(Self { size, marks: RefCell::default(), draft: RefCell::default(), rev: LiveRev::new() })
    }

    pub(crate) fn marks(&self) -> Ref<'_, Vec<Mark>> {
        self.marks.borrow()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.marks.borrow().is_empty()
    }

    /// `at`, points in a layer `drawn` points large, in the image's pixels and inside it.
    fn pixel(&self, at: [f32; 2], drawn: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| {
            let max = self.size[i].max(1.0);
            let v = at[i] / drawn[i].max(1.0) * max;
            if v.is_finite() { v.clamp(0.0, max) } else { 0.0 }
        })
    }

    pub(crate) fn begin(&self, tool: Tool, hue: Hue, at: [f32; 2], drawn: [f32; 2]) {
        *self.draft.borrow_mut() = Some(Mark::new(tool, hue, self.pixel(at, drawn)));
        self.rev.bump();
    }

    pub(crate) fn extend(&self, at: [f32; 2], drawn: [f32; 2]) {
        if let Some(mark) = self.draft.borrow_mut().as_mut() {
            mark.extend(self.pixel(at, drawn));
        }
        self.rev.bump();
    }

    /// Keeps the mark being drawn, or drops it (`keep` false: the drag was cancelled).
    pub(crate) fn finish(&self, keep: bool) {
        let draft = self.draft.borrow_mut().take();
        if let Some(mark) = draft
            && keep
            && mark.keeps(pen_width(self.size))
        {
            self.marks.borrow_mut().push(mark);
        }
        self.rev.bump();
    }

    pub(crate) fn undo(&self) {
        self.marks.borrow_mut().pop();
        self.rev.bump();
    }

    /// Every mark on a layer `drawn` points large.
    pub(crate) fn paint(&self, drawn: [f32; 2], mut shape: Shape) -> Shape {
        let k = [drawn[0] / self.size[0].max(1.0), drawn[1] / self.size[1].max(1.0)];
        let pen = pen_width(self.size);
        let marks = self.marks.borrow();
        let draft = self.draft.borrow();
        for mark in marks.iter().chain(draft.iter()) {
            for line in mark.lines(pen) {
                let points: Vec<[f32; 2]> = line.points.iter().map(|p| [p[0] * k[0], p[1] * k[1]]).collect();
                shape = shape.stroke_with(points, line.closed, pen * k[0], LineCap::Round, mark.hue.color());
            }
        }
        shape
    }
}

/// The drawn copy on its way from the worker.
pub(crate) type Job = Arc<Mutex<Option<Result<Vec<u8>, String>>>>;

/// Where a drawing is between opening and its copy landing in the message.
pub(crate) enum Phase {
    Drawing,
    /// The copy couldn't be made or added; the marks are still there.
    Failed,
    /// Asked to leave with marks on the image.
    Leaving,
    Saving(Job),
}

/// One drawing: the tool in hand and the marks so far.
pub(crate) struct Sheet {
    pub(crate) tool: Tool,
    pub(crate) hue: Hue,
    pub(crate) phase: Phase,
    pub(crate) ink: Rc<Ink>,
}

/// Whether the open image is being drawn on.
#[derive(Default)]
pub(crate) enum Markup {
    #[default]
    Off,
    On(Sheet),
}

impl Markup {
    pub(crate) fn open(size: [f32; 2]) -> Self {
        Self::On(Sheet { tool: Tool::Pen, hue: Hue::Red, phase: Phase::Drawing, ink: Ink::new(size) })
    }

    pub(crate) fn sheet(&self) -> Option<&Sheet> {
        match self {
            Self::On(sheet) => Some(sheet),
            Self::Off => None,
        }
    }

    pub(crate) fn sheet_mut(&mut self) -> Option<&mut Sheet> {
        match self {
            Self::On(sheet) => Some(sheet),
            Self::Off => None,
        }
    }

    /// The finished copy, once.
    pub(crate) fn landed(&self) -> Option<Result<Vec<u8>, String>> {
        match self.sheet().map(|s| &s.phase) {
            Some(Phase::Saving(job)) => job.lock().unwrap_or_else(|e| e.into_inner()).take(),
            _ => None,
        }
    }
}

/// Makes the copy of `bytes` with `marks` on it off the UI thread, and wakes the window when it is
/// ready. `size` is what the marks were drawn against.
pub(crate) fn start(bytes: Arc<[u8]>, ink: &Ink, waker: Option<Waker>) -> std::io::Result<Job> {
    let job = Job::default();
    let (out, marks, size) = (job.clone(), ink.marks().clone(), ink.size);
    rune::task::spawn("image-markup", move || {
        let done = flatten(&bytes, &marks, size);
        *out.lock().unwrap_or_else(|e| e.into_inner()) = Some(done);
        if let Some(wake) = waker {
            wake();
        }
    })?;
    Ok(job)
}

/// The image in `bytes` as a PNG with `marks` on it, at its own size, halved only as often as an
/// attachment's size limit needs.
#[cfg(not(target_arch = "wasm32"))]
fn flatten(bytes: &[u8], marks: &[Mark], size: [f32; 2]) -> Result<Vec<u8>, String> {
    let cache = rune::ImageCache::new(Arc::new(|| {}));
    let limits = rune::ImageLimits::new()
        .with_max_side(16384)
        .with_max_alloc(256 * 1024 * 1024)
        .with_first_frame_only(true)
        .with_mips(false);
    let image = cache.load_with_limits(bytes, limits);
    image.wait().map_err(ToString::to_string)?;
    let (mut w, mut h, mut rgba) = image.to_rgba().ok_or("the image has no pixels")?;
    draw(&mut rgba, w, h, marks, size);
    loop {
        let png = rune::encode_png_rgba8(w, h, &rgba).map_err(|e| e.to_string())?;
        if png.len() <= crate::composer::attachments::MAX_BYTES || w < 2 || h < 2 {
            return Ok(png);
        }
        (w, h, rgba) = halve(w, h, &rgba);
    }
}

/// The browser build has no image codecs, and offers no Draw button.
#[cfg(target_arch = "wasm32")]
fn flatten(_: &[u8], _: &[Mark], _: [f32; 2]) -> Result<Vec<u8>, String> {
    Err("not available in the browser".into())
}

/// Paints `marks` over straight-alpha `rgba`, `w`×`h` pixels, smoothing their edges.
#[cfg(not(target_arch = "wasm32"))]
fn draw(rgba: &mut [u8], w: u32, h: u32, marks: &[Mark], size: [f32; 2]) {
    let k = [w as f32 / size[0].max(1.0), h as f32 / size[1].max(1.0)];
    let pen = pen_width(size);
    let radius = pen * k[0] / 2.0;
    for mark in marks {
        let ink = mark.hue.rgb();
        for line in mark.lines(pen) {
            let points: Vec<[f32; 2]> = line.points.iter().map(|p| [p[0] * k[0], p[1] * k[1]]).collect();
            let last = line.closed.then(|| [points[points.len() - 1], points[0]]);
            for [a, b] in points.windows(2).map(|s| [s[0], s[1]]).chain(last) {
                segment(rgba, w, h, a, b, radius, ink);
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn segment(rgba: &mut [u8], w: u32, h: u32, a: [f32; 2], b: [f32; 2], radius: f32, ink: [u8; 3]) {
    let reach = radius + 1.0;
    let span = |i: usize, max: u32| {
        let from = (a[i].min(b[i]) - reach).floor().max(0.0) as u32;
        let to = (a[i].max(b[i]) + reach).ceil().max(0.0) as u32;
        from..to.min(max)
    };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dy * dy;
    for y in span(1, h) {
        for x in span(0, w) {
            let (px, py) = (x as f32 + 0.5 - a[0], y as f32 + 0.5 - a[1]);
            let t = if len2 > 0.0 { ((px * dx + py * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let cover = (radius + 0.5 - (px - t * dx).hypot(py - t * dy)).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let at = (y as usize * w as usize + x as usize) * 4;
            let under = f32::from(rgba[at + 3]) / 255.0 * (1.0 - cover);
            let alpha = cover + under;
            for (px, ink) in rgba[at..at + 3].iter_mut().zip(ink) {
                *px = ((f32::from(ink) * cover + f32::from(*px) * under) / alpha).round() as u8;
            }
            rgba[at + 3] = (alpha * 255.0).round() as u8;
        }
    }
}

/// `rgba` at half its size, each pixel the mean of the four it covers.
#[cfg(not(target_arch = "wasm32"))]
fn halve(w: u32, h: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(nw as usize * nh as usize * 4);
    for y in 0..nh as usize {
        for x in 0..nw as usize {
            let at = |dx: usize, dy: usize| ((y * 2 + dy) * w as usize + x * 2 + dx) * 4;
            let four = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            let alpha: u32 = four.iter().map(|i| u32::from(rgba[i + 3])).sum();
            for c in 0..3 {
                let sum: u32 = four.iter().map(|i| u32::from(rgba[i + c]) * u32::from(rgba[i + 3])).sum();
                out.push((sum / alpha.max(1)) as u8);
            }
            out.push((alpha / 4) as u8);
        }
    }
    (nw, nh, out)
}
