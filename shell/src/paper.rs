//! The page on the panel, drawn with [Tusche](tusche).
//!
//! Rosie's SDK draws everything around the page and knows nothing of the page itself: the
//! page is a hole in its screen ([`Paper::set_hole`]). What is in the hole is a [`Sheet`]:
//! what changed in the engine's picture goes out at once as black and white dots, in the
//! panel's direct mode where it has one, and once it stands still it is shown again in the
//! panel's sixteen greys. A page turns in the time of a key press and is read in full
//! quality. After some pages ([`Paper::page`]) the whole panel is driven clean instead,
//! which takes the shadows with it.
//!
//! Two that draw on one panel must agree on what it holds. [`Through`] stands before the
//! display: the SDK's updates lose their part in the hole, an update that drives every dot
//! (after sleep, or now and then against shadows) takes the page along, and what the hole
//! leaves behind when it closes is drawn over.

use crate::settings::{Look, Motion};
use rosie_app::rosie_platform::{Display, DisplayCaps, Frame, Platform, Refresh, Waveform};
use rosie_app::rosie_ui::Rect;
use rosie_app::Ctx;
use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;
use std::time::Duration;
use tusche::present::{Flush, Options, Pass, Presenter, Rest};
use tusche::{Full, Leave, Mode, Pace, Panel, Pattern, Surface, Update, View};

/// A tile's side. The page is whole tiles: 33 of them across the panel's 825 dots.
pub const TILE: u32 = 25;

/// The panel as both sides know it.
pub struct Paper {
    size: (u32, u32),
    /// What the panel has, or is on its way to.
    pixels: RefCell<Vec<u8>>,
    hole: Cell<Option<Rect>>,
    /// The hole closed or moved: what was in it is still on the panel.
    left: Cell<bool>,
    /// The sheet is sending, not the SDK.
    sheet: Cell<bool>,
    /// The SDK drove every dot of the panel since the sheet last asked.
    whole: Cell<bool>,
    /// The panel's direct mode may be used, by the sheet and by the SDK.
    direct: Cell<bool>,
    /// Pages shown since every dot was driven, and whether that is to be done now.
    pages: Cell<u32>,
    clean: Cell<bool>,
}

impl Paper {
    pub fn new(w: u32, h: u32) -> Rc<Paper> {
        Rc::new(Paper {
            size: (w, h),
            pixels: RefCell::new(vec![255; (w * h) as usize]),
            hole: Cell::new(None),
            left: Cell::new(false),
            sheet: Cell::new(false),
            whole: Cell::new(false),
            direct: Cell::new(true),
            pages: Cell::new(0),
            clean: Cell::new(false),
        })
    }

    /// Another page is shown. The panel is driven clean once `every` of them were.
    pub fn page(&self, every: u32) {
        self.pages.set(self.pages.get() + 1);
        if every > 0 && self.pages.get() >= every {
            self.clean.set(true);
        }
    }

    /// Drive every dot of the panel once the page stands still.
    pub fn clean(&self) {
        self.clean.set(true);
    }

    fn cleaned(&self) {
        self.pages.set(0);
        self.clean.set(false);
    }

    pub fn set_direct(&self, on: bool) {
        self.direct.set(on);
    }

    pub fn hole(&self) -> Option<Rect> {
        self.hole.get()
    }

    /// Where the page is from now on. To be said before the SDK shows the view that has it.
    pub fn set_hole(&self, r: Option<Rect>) {
        if self.hole.get() != r {
            self.left.set(self.left.get() || self.hole.get().is_some());
            self.hole.set(r);
        }
    }

    /// `platform` with this paper before its display.
    pub fn before(self: &Rc<Self>, mut platform: Platform) -> Platform {
        platform.display = Box::new(Through {
            paper: self.clone(),
            inner: platform.display,
        });
        platform
    }
}

impl Paper {
    /// The SDK goes direct where the panel can, whatever this app's settings say.
    fn allowed(&self, mut r: Refresh) -> Refresh {
        if r.waveform == Waveform::Direct && !self.direct.get() {
            r.waveform = Waveform::Fast;
        }
        r
    }
}

struct Through {
    paper: Rc<Paper>,
    inner: Box<dyn Display>,
}

impl Display for Through {
    fn size(&self) -> (u32, u32) {
        self.inner.size()
    }
    fn dpi(&self) -> u32 {
        self.inner.dpi()
    }
    fn present(&mut self, frame: &Frame, refresh: &[Refresh]) -> io::Result<()> {
        let p = &self.paper;
        if p.sheet.get() || (frame.width, frame.height) != p.size {
            return self.inner.present(frame, refresh);
        }
        let w = frame.width as usize;
        let hole = p.hole.get();
        let mut pixels = p.pixels.borrow_mut();
        for (y, (to, from)) in pixels
            .chunks_exact_mut(w)
            .zip(frame.pixels.chunks_exact(w))
            .enumerate()
        {
            match hole.filter(|h| (h.y..h.bottom()).contains(&(y as i32))) {
                Some(h) => {
                    to[..h.x as usize].copy_from_slice(&from[..h.x as usize]);
                    to[h.right() as usize..].copy_from_slice(&from[h.right() as usize..]);
                }
                None => to.copy_from_slice(from),
            }
        }
        let every = |r: &Refresh| r.full && r.rect == Rect::new(0, 0, frame.width, frame.height);
        let list = if let Some(r) = refresh.iter().find(|r| every(r)) {
            p.whole.set(true);
            p.cleaned();
            vec![*r]
        } else if p.left.get() {
            // The SDK does not know what the page left: everything that differs, in greys.
            vec![Refresh {
                rect: Rect::new(0, 0, frame.width, frame.height),
                waveform: Waveform::Gl16,
                full: false,
            }]
        } else {
            refresh.iter().flat_map(|r| around(r, hole)).collect()
        };
        let list: Vec<Refresh> = list.into_iter().map(|r| p.allowed(r)).collect();
        if !list.is_empty() {
            self.inner.present(
                &Frame {
                    pixels: &pixels,
                    ..*frame
                },
                &list,
            )?;
            p.left.set(false);
        }
        Ok(())
    }
    fn wait_idle(&mut self, timeout: Duration) -> io::Result<()> {
        self.inner.wait_idle(timeout)
    }
    fn caps(&mut self) -> DisplayCaps {
        self.inner.caps()
    }
    fn read_rect(&mut self, r: Rect, out: &mut [u8]) -> io::Result<bool> {
        self.inner.read_rect(r, out)
    }
    fn game_mode(&mut self, on: bool) {
        self.inner.game_mode(on);
    }
}

/// `r` without what of it is in `hole`.
fn around(r: &Refresh, hole: Option<Rect>) -> Vec<Refresh> {
    let a = r.rect;
    let i = hole.map(|h| a.intersect(&h)).unwrap_or_default();
    if i.is_empty() {
        return vec![*r];
    }
    let part = |x: i32, y: i32, right: i32, bottom: i32| Refresh {
        rect: Rect::new(x, y, (right - x).max(0) as u32, (bottom - y).max(0) as u32),
        ..*r
    };
    let mut v = vec![
        part(a.x, a.y, a.right(), i.y),
        part(a.x, i.bottom(), a.right(), a.bottom()),
        part(a.x, i.y, i.x, i.bottom()),
        part(i.right(), i.y, a.right(), i.bottom()),
    ];
    v.retain(|p| !p.rect.is_empty());
    v
}

/// A page is read, not played: a tile goes out again when the panel has shown it, and a
/// change of the whole page (a turn, a new page) as one picture. The engine's pictures are
/// whole, so nothing waits for more of one.
const PACE: Pace = Pace {
    gap_ms: 125,
    big_percent: 25,
    settle_ms: None,
    max_in_flight: 32,
    flight_ms: 300,
    backoff_ms: 80,
    backoff_most_ms: 640,
    max_rects: 6,
    leave: Leave::Together,
};

/// The direct mode turns a dot in half the time of the fast one.
fn pace(look: &Look, direct: bool) -> Pace {
    match look.motion {
        // As Inkboy's: a tile may go at every look (dots on their way are turned round), as
        // few enough rectangles that the driver's 64 updates are not used up.
        Motion::Sixty => Pace {
            gap_ms: 14,
            flight_ms: if direct { 220 } else { 430 },
            max_in_flight: 48,
            max_rects: 3,
            ..PACE
        },
        Motion::Quick if direct => Pace {
            gap_ms: 65,
            flight_ms: 220,
            ..PACE
        },
        _ => PACE,
    }
}

/// How long a tile must stand before it is shown in greys. Until those are there the panel
/// cannot show anything else in it: while a page loads, longer than from one picture of it
/// to the next.
const STILL_MS: u64 = 500;
const STILL_LOADING_MS: u64 = 1500;
/// The panel is driven clean this long after it was due, though something still moves.
const CLEAN_ANYWAY_MS: u64 = 4000;

/// The panel as Tusche is given it.
///
/// Tusche sends a tile's first change after it was shown in greys in the slow two-level
/// mode, as the quickest modes drive a dot only from black or white. But the page is in
/// greys whenever somebody has read it: every turn would go out that way and none direct.
/// The direct mode drives a dot from a grey too, so where the panel has it, it is used.
struct Quickest<'a>(tusche_rosie::Display<'a>);

impl Panel for Quickest<'_> {
    fn present(&mut self, frame: &tusche::Frame, updates: &[Update]) -> Result<(), Full> {
        let direct = self.0.direct;
        let updates: Vec<Update> = updates
            .iter()
            .map(|u| match u.mode {
                Mode::Mono if direct => Update {
                    mode: Mode::Direct,
                    ..*u
                },
                _ => *u,
            })
            .collect();
        self.0.present(frame, &updates)
    }
    fn supports(&self, mode: Mode) -> bool {
        self.0.supports(mode)
    }
}

/// What each grey of a page is shown as. Pale text is hard to read on paper: with a
/// darkness, greys are darker and what is nearly white is white.
fn shades(darkness: u8) -> [u8; 256] {
    let power = match darkness {
        0 => return std::array::from_fn(|i| i as u8),
        1 => 1.6,
        _ => 2.6,
    };
    std::array::from_fn(|i| ((i as f32 / 240.0).min(1.0).powf(power) * 255.0).round() as u8)
}

/// `loading`: more pictures come. `clean`: the panel is driven clean soon, so tiles are
/// not shown in greys before that.
fn options(look: &Look, loading: bool, clean: bool) -> Options {
    let rest = Rest {
        still_ms: if loading { STILL_LOADING_MS } else { STILL_MS },
        // A part of the page that moves by itself wears without a page being turned.
        flash_wear: if look.refresh == 0 { 0 } else { 12 },
        grey_ms: 500,
        max_rects: 4,
        each_tile: true,
        foresee: None,
    };
    // A pale grey has the same dots as white. Its tiles go out too, though no dot of
    // them turns: only what went out quick is shown again in greys.
    Options {
        rest: (!clean).then_some(rest),
        skip_unchanged: false,
        whole_after_full: true,
        quick: if look.greys {
            Mode::Quick4
        } else {
            Mode::Quick
        },
        direct: look.direct,
        ..Options::default()
    }
}

/// The page in its hole.
pub struct Sheet {
    paper: Rc<Paper>,
    at: Rect,
    /// The engine's picture, cut or filled up to the hole.
    grey: Vec<u8>,
    dots: Surface,
    show: Presenter,
    /// For the page at rest.
    greys: Pattern,
    look: Look,
    shades: [u8; 256],
    /// There is a picture that was not looked at yet.
    news: bool,
    /// Something was last sent, and driving the panel clean was first due (ms).
    sent_ms: Option<u64>,
    due_ms: Option<u64>,
    changed: Vec<usize>,
    spot: Option<Rect>,
    fresh: bool,
    moving: bool,
}

impl Sheet {
    /// A sheet for the hole `at`, which is whole tiles.
    pub fn new(paper: &Rc<Paper>, at: Rect, look: Look) -> Sheet {
        let (w, h) = (at.w as usize, at.h as usize);
        // Letters have soft edges: near black is black and near white is white, or every
        // letter would wear a fringe of dots until the page rests.
        let mut dots = Surface::new(
            View::scaled(w, h, 1, 1),
            TILE as usize,
            Pattern::bayer4().clamped(80, 208),
            1,
        );
        dots.set_greys(Surface::plain_greys());
        if look.greys {
            dots.set_levels(4);
        }
        Sheet {
            paper: paper.clone(),
            at,
            grey: vec![255; w * h],
            dots,
            show: Presenter::new(
                tusche::Rect::new(at.x, at.y, at.w, at.h),
                TILE,
                PACE,
                options(&look, false, false),
            ),
            greys: Pattern::bayer4(),
            look,
            shades: shades(look.darkness),
            news: true,
            sent_ms: None,
            due_ms: None,
            changed: Vec::new(),
            spot: None,
            fresh: true,
            moving: false,
        }
    }

    pub fn at(&self) -> Rect {
        self.at
    }

    /// The engine's picture, `width` across. It may be a little larger or smaller than the
    /// hole: the engine counts in CSS pixels.
    pub fn picture(&mut self, pixels: &[u8], width: usize) {
        let w = self.at.w as usize;
        let mut rows = pixels.chunks_exact(width.max(1));
        for to in self.grey.chunks_exact_mut(w) {
            let n = rows.next().map_or(0, |from| {
                let n = w.min(from.len());
                for (t, f) in to.iter_mut().zip(from) {
                    *t = self.shades[*f as usize];
                }
                n
            });
            to[n..].fill(255);
        }
        self.news = true;
    }

    /// The spot under a finger, turned dark: the page's own answer takes longer. `None`:
    /// the finger is gone.
    pub fn touch(&mut self, spot: Option<Rect>) {
        for r in [self.spot, spot].into_iter().flatten() {
            self.show.mark_rect(tusche::Rect::new(r.x, r.y, r.w, r.h));
        }
        self.spot = spot;
    }

    /// Send what is due. `loading`: the page is not all there yet. `true` as long as there
    /// is more to come.
    pub fn flush(&mut self, now_ms: u64, loading: bool, cx: &mut Ctx) -> bool {
        let (w, h) = self.paper.size;
        let paper = self.paper.clone();
        let mut pixels = paper.pixels.borrow_mut();
        if paper.whole.replace(false) || self.fresh {
            self.fresh = false;
            self.show.redrawn(&tusche::Frame {
                pixels: &pixels,
                width: w as usize,
                height: h as usize,
            });
        }
        // Looking at 866,000 dots takes the reader a while: only when there are new ones.
        if std::mem::take(&mut self.news) {
            self.dots.look(&self.grey, &mut self.changed);
            for &i in &self.changed {
                self.show.mark(i);
            }
        }
        if !paper.clean.get() {
            self.due_ms = None;
        } else if self.due_ms.is_none() {
            self.due_ms = Some(now_ms);
        }
        self.show
            .set_options(options(&self.look, loading, self.due_ms.is_some()));
        if !self.moving && !self.show.at_rest() {
            // Dots on their way may be turned round, and the panel stays awake.
            self.moving = true;
            cx.platform_mut().display.game_mode(true);
        }
        let quick = tusche_rosie::quickest(cx);
        let mut panel = tusche_rosie::Display::new(cx, quick);
        panel.direct &= self.look.direct;
        self.show.sender().set_pace(pace(&self.look, panel.direct));
        let mut panel = Quickest(panel);
        let (at, stride, spot) = (self.at, w as usize, self.spot);
        let (dots, greys, grey) = (&mut self.dots, &self.greys, &self.grey);
        paper.sheet.set(true);
        let done = self.show.flush(
            now_ms,
            &mut panel,
            &mut pixels,
            stride,
            |i, r, pass, pixels| {
                match pass {
                    Pass::Quick => {
                        dots.draw(i);
                        dots.blit(i, pixels, stride, (at.x as usize, at.y as usize));
                    }
                    Pass::Clean => in_greys(greys, grey, at, tusche_rosie::rect(r), pixels, stride),
                }
                let dark = spot
                    .map(|s| s.intersect(&tusche_rosie::rect(r)))
                    .unwrap_or_default();
                for y in dark.y as usize..dark.bottom() as usize {
                    for p in &mut pixels
                        [y * stride + dark.x as usize..y * stride + dark.right() as usize]
                    {
                        *p = 255 - *p;
                    }
                }
            },
        );
        paper.sheet.set(false);
        if matches!(done, Flush::Sent { .. } | Flush::Full) {
            self.sent_ms = Some(now_ms);
        }
        let stood = self.sent_ms.map_or(u64::MAX, |t| now_ms.saturating_sub(t));
        if let Some(due) = self.due_ms {
            let still = !loading && self.show.at_rest() && stood >= STILL_MS;
            if self.spot.is_none() && (still || now_ms.saturating_sub(due) >= CLEAN_ANYWAY_MS) {
                self.drive_clean(cx, &mut pixels);
            }
        }
        // Until the greys are out the panel stays awake and never makes the app wait.
        let more = !self.show.at_rest()
            || !matches!(done, Flush::Idle | Flush::Unchanged)
            || self.due_ms.is_some()
            || stood <= STILL_MS + 100;
        if self.moving && !more {
            self.still(cx);
        }
        more
    }

    /// The page in greys, with every dot of the panel driven: no shadow stays. What is
    /// around the page goes along.
    fn drive_clean(&mut self, cx: &mut Ctx, pixels: &mut [u8]) {
        let (w, h) = self.paper.size;
        in_greys(
            &self.greys,
            &self.grey,
            self.at,
            self.at,
            pixels,
            w as usize,
        );
        // Below a page that was made smaller is Rosie's keyboard, which Rosie may have drawn
        // itself: what this app has for those rows is not what is there.
        let bottom = if (self.at.bottom() as u32) < h - crate::ui::FOOT_H {
            self.at.bottom() as u32
        } else {
            h
        };
        self.paper.sheet.set(true);
        let sent = cx.platform_mut().display.present(
            &Frame {
                width: w,
                height: h,
                pixels,
            },
            &[Refresh {
                rect: Rect::new(0, 0, w, bottom),
                waveform: Waveform::Gc16,
                full: true,
            }],
        );
        self.paper.sheet.set(false);
        // Refused (the panel has enough to do): again at the next look.
        if sent.is_ok() {
            self.show.redrawn(&tusche::Frame {
                pixels,
                width: w as usize,
                height: h as usize,
            });
            self.paper.cleaned();
            self.due_ms = None;
        }
    }

    /// Nothing moves, or something else is on the screen.
    pub fn still(&mut self, cx: &mut Ctx) {
        if std::mem::take(&mut self.moving) {
            cx.platform_mut().display.game_mode(false);
        }
    }
}

/// `r` of the screen, in the hole `at`, in the panel's sixteen greys.
fn in_greys(greys: &Pattern, grey: &[u8], at: Rect, r: Rect, pixels: &mut [u8], stride: usize) {
    for y in r.y as usize..r.bottom() as usize {
        let line = (y - at.y as usize) * at.w as usize;
        for x in r.x as usize..r.right() as usize {
            pixels[y * stride + x] = greys.level(grey[line + x - at.x as usize], x, y, 16);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn darker_greys_and_white_paper() {
        assert!(shades(0).iter().enumerate().all(|(i, &v)| i == v as usize));
        let (one, two) = (shades(1), shades(2));
        assert_eq!((one[0], one[240], two[255]), (0, 255, 255));
        assert!(two[150] < one[150] && one[150] < 150);
        assert!(two.windows(2).all(|v| v[0] <= v[1]));
    }

    fn r(x: i32, y: i32, w: u32, h: u32) -> Refresh {
        Refresh {
            rect: Rect::new(x, y, w, h),
            waveform: Waveform::Du,
            full: false,
        }
    }

    #[test]
    fn updates_go_around_the_hole() {
        let hole = Some(Rect::new(10, 10, 20, 20));
        assert_eq!(around(&r(0, 0, 40, 10), hole), [r(0, 0, 40, 10)]);
        assert_eq!(around(&r(12, 12, 5, 5), hole), []);
        let all = around(&r(0, 0, 40, 40), hole);
        assert_eq!(
            all,
            [
                r(0, 0, 40, 10),
                r(0, 30, 40, 10),
                r(0, 10, 10, 20),
                r(30, 10, 10, 20)
            ]
        );
        assert_eq!(around(&r(0, 0, 40, 40), None), [r(0, 0, 40, 40)]);
    }
}
