//! Drawing on the open image, as Draw on Image does in the mobile apps: a pencil in the preview's
//! corner swaps the preview for the fitted image under a pen, an arrow and a box. Done hands the
//! host a copy with the marks on it (`TimelineHost::add_drawing`); the original never changes.

use std::rc::Rc;

use rune::{Drag, El, Key, KeyEvent, LineCap, Phase as Press, Shape, SurfaceFit, Tx, el, row, text};
use rune_kit::{ButtonVariant, IconButton, IconButtonVariant, Kit};
use rune_theme_opencode::icons as ic;

use super::super::markup::{self, Hue, Ink, Markup, Phase, Sheet, Tool};
use super::{Resolution, Viewing, natural_of};
use crate::TimelineHost;
use crate::palette::{Elevate as _, Pal};

const KEY: &str = "image-markup";
/// Points from the window's edges to the bars.
const INSET: f32 = 12.0;

/// The pencil in the preview's top corner.
pub(super) fn draw_button<S: TimelineHost>(p: &Pal) -> El {
    let button = IconButton::new(&ic::PENCIL_LINE)
        .variant(IconButtonVariant::Ghost)
        .label("Draw on image")
        .help("Draw on image")
        .on_press(open::<S>)
        .build(&crate::palette::kit(p))
        .key("image-markup-open");
    bar(p, "image-markup-corner").pin(None, Some(INSET), Some(INSET), None).child(button)
}

/// Whether the open image can be drawn on: its full picture shows, and its bytes are here.
pub(super) fn ready<S: TimelineHost>(s: &S, v: &Viewing) -> bool {
    !cfg!(target_arch = "wasm32")
        && s.takes_drawing()
        && matches!(v.resolution, Resolution::Ready(_))
        && natural_of(v).is_some()
}

fn open<S: TimelineHost>(s: &mut S, tx: &mut Tx) {
    let Some([w, h]) = s.media_store().viewing.as_ref().and_then(natural_of) else { return };
    let store = s.media_store_mut();
    store.zoom.reset();
    store.markup = Markup::open([w as f32, h as f32]);
    tx.instant();
    tx.focus(KEY, false);
}

/// Back to the plain preview.
fn leave<S: TimelineHost>(s: &mut S, tx: &mut Tx) {
    s.media_store_mut().markup = Markup::Off;
    tx.instant();
    tx.focus(rune_kit::image_zoom::CLOSE_KEY, false);
}

/// Cancel and Escape: marks are thrown away only once asked about.
fn cancel<S: TimelineHost>(s: &mut S, tx: &mut Tx) {
    let Some(sheet) = s.media_store().markup.sheet() else { return };
    let next = match sheet.phase {
        Phase::Saving(_) => return,
        Phase::Leaving => Phase::Drawing,
        Phase::Drawing | Phase::Failed if sheet.ink.is_empty() => return leave(s, tx),
        Phase::Drawing | Phase::Failed => Phase::Leaving,
    };
    set_phase(s, next);
}

fn set_phase<S: TimelineHost>(s: &mut S, phase: Phase) {
    if let Some(sheet) = s.media_store_mut().markup.sheet_mut() {
        sheet.phase = phase;
    }
}

fn undo<S: TimelineHost>(s: &mut S) {
    if let Some(sheet) = s.media_store_mut().markup.sheet_mut()
        && matches!(sheet.phase, Phase::Drawing | Phase::Failed)
    {
        sheet.ink.undo();
        sheet.phase = Phase::Drawing;
    }
}

fn save<S: TimelineHost>(s: &mut S) {
    let store = s.media_store();
    let Some(sheet) = store.markup.sheet() else { return };
    if sheet.ink.is_empty() || matches!(sheet.phase, Phase::Saving(_)) {
        return;
    }
    let job = store
        .viewing
        .as_ref()
        .and_then(|v| store.image_bytes(&v.dragged))
        .and_then(|(bytes, _)| markup::start(bytes, &sheet.ink, store.waker.clone()).ok());
    set_phase(s, job.map_or(Phase::Failed, Phase::Saving));
}

/// Hands a finished copy to the host, which closes the viewer. True when anything changed.
pub(super) fn poll(s: &mut dyn super::ops::ViewerOps, tx: &mut Tx) -> bool {
    let Some(done) = s.media_store().markup.landed() else { return false };
    let original = s.media_store().viewing.as_ref().map(|v| v.dragged.clone());
    let added = match (done, original) {
        (Ok(png), Some(original)) => s.add_drawing(&original, png, tx),
        (Err(e), _) => {
            std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("draw on image: {e}\n")).ok();
            false
        }
        (Ok(_), None) => false,
    };
    let store = s.media_store_mut();
    if added {
        store.markup = Markup::Off;
        store.viewing = None;
        tx.instant();
    } else if let Some(sheet) = store.markup.sheet_mut() {
        sheet.phase = Phase::Failed;
    }
    true
}

fn press<S: TimelineHost>(s: &mut S, d: &mut Drag, tx: &mut Tx) {
    let Some(sheet) = s.media_store().markup.sheet() else { return };
    let ink = sheet.ink.clone();
    let (at, drawn) = ([d.x, d.y], [d.w, d.h]);
    match d.phase {
        Press::Down => {
            if matches!(sheet.phase, Phase::Drawing | Phase::Failed) {
                ink.begin(sheet.tool, sheet.hue, at, drawn);
            }
            tx.focus(KEY, false);
        }
        Press::Move => {
            ink.extend(at, drawn);
            tx.live_only();
        }
        Press::Up => {
            ink.finish(!d.cancelled());
            // The first mark turns Undo and Done on.
            if let Some(sheet) = s.media_store_mut().markup.sheet_mut()
                && matches!(sheet.phase, Phase::Failed)
            {
                sheet.phase = Phase::Drawing;
            }
        }
    }
}

fn key<S: TimelineHost>(s: &mut S, ev: &KeyEvent) -> bool {
    let m = ev.mods;
    if (m.cmd || m.ctrl) && !m.shift && !m.alt && matches!(ev.key, Key::Command('z')) {
        undo(s);
        return true;
    }
    false
}

/// The image under the marks, with its bars, in place of the preview.
pub(super) fn view<S: TimelineHost>(p: &Pal, sheet: &Sheet, v: &Viewing, window: [f32; 2]) -> El {
    let k = crate::palette::kit(p);
    let [x, y, w, h] = super::shown(natural_of(v), window[0], window[1]);
    let ink: Rc<Ink> = sheet.ink.clone();
    let rev = ink.rev.clone();
    let layer = el()
        .key("image-markup-ink")
        .absolute(0.0, 0.0)
        .size(w, h)
        .shape_with_live(&rev, move |size, _, shape| ink.paint(size, shape))
        .inert();
    let canvas = el()
        .key("image-markup-canvas")
        .role("img")
        .label(v.name.clone())
        .absolute(x, y)
        .size(w, h)
        .clip_soft(0.0)
        .pixels_fit(v.resolution.shown().pixels(), SurfaceFit::Fill)
        .cursor(rune::Cursor::Crosshair)
        .on_drag(press::<S>)
        .touch_drags_at_once()
        .child(layer);
    el().key(KEY)
        .role("dialog")
        .label("Draw on image")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .focusable(true)
        .no_focus_ring()
        .modal_tx(false, cancel::<S>)
        .on_wheel(|_: &mut S, _, _: &mut Tx| true)
        .on_key(|s: &mut S, ev: &KeyEvent, _: &mut Tx| key(s, ev))
        .child(canvas)
        .child(row().pin(Some(0.0), None, Some(0.0), Some(INSET)).justify_center().child(tools::<S>(p, &k, sheet)))
        .child(actions::<S>(p, &k, sheet).pin(None, Some(INSET), Some(INSET), None))
}

/// The tools and the colours, where the preview's zoom bar sits.
fn tools<S: TimelineHost>(p: &Pal, k: &Kit, sheet: &Sheet) -> El {
    let mut out = bar(p, "image-markup-tools");
    for tool in Tool::ALL {
        let button = match tool {
            Tool::Pen => IconButton::new(&ic::PENCIL_LINE),
            Tool::Arrow => IconButton::new(&ic::OUTLINE_ARROW_UP_RIGHT),
            Tool::Box => IconButton::from_el_with(|ink| {
                let square = [[2.5, 3.5], [13.5, 3.5], [13.5, 12.5], [2.5, 12.5]];
                el().size(16.0, 16.0).shape(Shape::with_capacity(1).stroke_with(square, true, 1.0, LineCap::Round, ink))
            }),
        };
        out = out.child(
            button
                .variant(IconButtonVariant::GhostMuted)
                .label(tool.name())
                .help(tool.name())
                .pressed(sheet.tool == tool)
                .on_press(move |s: &mut S, _: &mut Tx| {
                    if let Some(sheet) = s.media_store_mut().markup.sheet_mut() {
                        sheet.tool = tool;
                    }
                })
                .build(k)
                .key(tool.name()),
        );
    }
    out = out.child(el().key("divider").size(1.0, 16.0).mx(4.0).fill(p.border));
    for hue in Hue::ALL {
        let on = sheet.hue == hue;
        let dot = el().size(14.0, 14.0).radius(7.0).fill(hue.color()).border(0.5, p.border);
        let dot = if on { dot.outline(1.5, 1.5, p.text) } else { dot };
        out = out.child(
            IconButton::from_el(dot)
                .variant(IconButtonVariant::Ghost)
                .label(hue.name())
                .help(hue.name())
                .on_press(move |s: &mut S, _: &mut Tx| {
                    if let Some(sheet) = s.media_store_mut().markup.sheet_mut() {
                        sheet.hue = hue;
                    }
                })
                .build(k)
                .key(hue.name()),
        );
    }
    out
}

/// Undo, Cancel and Done in the corner, or the question Cancel asks once there are marks.
fn actions<S: TimelineHost>(p: &Pal, k: &Kit, sheet: &Sheet) -> El {
    let out = bar(p, "image-markup-actions");
    let note = |label: &'static str| text(label).font(opencode_ui::widgets::LABEL).color(p.text).px(8.0);
    if matches!(sheet.phase, Phase::Leaving) {
        return out
            .child(note("Discard drawing?"))
            .child(
                opencode_ui::widgets::button("Keep drawing", ButtonVariant::Ghost)
                    .on_press(|s: &mut S, _: &mut Tx| set_phase(s, Phase::Drawing))
                    .build(k)
                    .key("keep"),
            )
            .child(opencode_ui::widgets::button("Discard", ButtonVariant::Danger).on_press(leave::<S>).build(k).key("discard"));
    }
    let saving = matches!(sheet.phase, Phase::Saving(_));
    let idle = saving || sheet.ink.is_empty();
    let out = if matches!(sheet.phase, Phase::Failed) { out.child(note("Couldn't add the drawing. Try again.")) } else { out };
    out.child(
        IconButton::new(&ic::OUTLINE_UNDO)
            .variant(IconButtonVariant::Ghost)
            .label("Undo")
            .help("Undo")
            .disabled(idle)
            .on_press(|s: &mut S, _: &mut Tx| undo(s))
            .build(k)
            .key("undo"),
    )
    .child(
        opencode_ui::widgets::button("Cancel", ButtonVariant::Ghost)
            .disabled(saving)
            .on_press(cancel::<S>)
            .build(k)
            .key("cancel"),
    )
    .child(
        opencode_ui::widgets::button(if saving { "Adding…" } else { "Done" }, ButtonVariant::Contrast)
            .disabled(idle)
            .on_press(|s: &mut S, _: &mut Tx| save(s))
            .build(k)
            .key("done"),
    )
}

/// The raised pill the preview's zoom bar draws.
fn bar(p: &Pal, key: &'static str) -> El {
    row().key(key).gap(2.0).padding(3.0).center_y().radius(9.0).fill(p.layer1).elevate(p.floating).no_window_drag()
}
