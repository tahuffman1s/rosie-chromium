//! The app on Rosie's simulated panel, with a page painted by the test in the engine's place.

use eros_chromium::screen::{paint, Screen};
use eros_chromium::ui::{Browser, Msg, View};
use rosie_app::rosie_platform::sim::{headless_in, SimHandle};
use rosie_app::rosie_platform::{Display, DisplayCaps, Frame, Key, Rect, Refresh, Waveform};
use rosie_app::rosie_ui::gesture::Dir;
use rosie_app::rosie_ui::widget::El;
use rosie_app::{parse_script, run_with, AppEnv, Ctx, Flow, RosieApp, TypedKey};
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

const W: usize = 825;
const H: usize = 1050;
const TOP: usize = 112;

/// The app, with everything it was told written down.
struct Watched(Browser, Rc<RefCell<Vec<Msg>>>);

impl RosieApp for Watched {
    type Msg = Msg;
    fn view(&mut self, cx: &Ctx) -> El<Msg> {
        self.0.view(cx)
    }
    fn update(&mut self, m: Msg, cx: &mut Ctx) -> Flow {
        self.1.borrow_mut().push(m.clone());
        self.0.update(m, cx)
    }
    fn key(&mut self, k: Key, cx: &mut Ctx) -> Option<Msg> {
        self.0.key(k, cx)
    }
    fn typed(&mut self, k: TypedKey, cx: &mut Ctx) -> Option<Msg> {
        self.0.typed(k, cx)
    }
    fn devices_changed(&mut self, k: u8, p: u8, cx: &mut Ctx) -> Option<Msg> {
        self.0.devices_changed(k, p, cx)
    }
    fn swipe(&mut self, d: Dir, cx: &mut Ctx) -> Option<Msg> {
        self.0.swipe(d, cx)
    }
    fn tick(&mut self, cx: &mut Ctx) -> Option<Msg> {
        self.0.tick(cx)
    }
    fn tick_every(&self) -> Option<Duration> {
        self.0.tick_every()
    }
}

/// Bands of every grey the panel has, so that dots and greys can be told apart.
fn picture() -> Vec<u8> {
    (0..W * H).map(|i| (i / W / 50 % 16 * 17) as u8).collect()
}

struct Ran {
    panel: SimHandle,
    msgs: Vec<Msg>,
}

impl Ran {
    fn row(&self, y: usize) -> Vec<u8> {
        self.panel.borrow().screen[y * W..(y + 1) * W].to_vec()
    }
    /// The page is on the panel in its greys.
    fn page_in_greys(&self) -> bool {
        (0..H).all(|y| {
            self.row(TOP + y)
                .iter()
                .all(|&v| v == (y / 50 % 16 * 17) as u8)
        })
    }
}

fn run(root: &Path, script: &str, set: impl FnOnce(&mut Browser)) -> Ran {
    let data = root.join("data");
    let env = AppEnv::from_lookup(|k| match k {
        "ROSIE_PLATFORM" => Some("sim".into()),
        "ROSIE_APP_DATA" => Some(data.display().to_string()),
        "ROSIE_BOOKS" => Some(root.join("books").display().to_string()),
        "ROSIE_APP_DIR" => Some(root.display().to_string()),
        _ => None,
    });
    let mut app = Browser::new(&env);
    let file = root.join("screen");
    let screen = Screen::create(&file, W as u32, H as u32).unwrap();
    paint(&file, W as u32, H as u32, 2, &picture());
    app.drew(screen);
    set(&mut app);
    let (platform, panel) = headless_in(root);
    let platform = app.paper.before(platform);
    panel.borrow_mut().script = parse_script(script).unwrap();
    let msgs = Rc::<RefCell<Vec<Msg>>>::default();
    assert_eq!(
        run_with(Watched(app, msgs.clone()), platform, env).unwrap(),
        0
    );
    if let Some(dir) = std::env::var_os("SHOTS") {
        let name = std::thread::current()
            .name()
            .unwrap_or("x")
            .replace(':', "_");
        panel
            .borrow()
            .save_png(&Path::new(&dir).join(format!("{name}.png")))
            .unwrap();
    }
    let msgs = msgs.borrow().clone();
    Ran { panel, msgs }
}

fn on_a_page(b: &mut Browser) {
    b.view = View::Page;
    b.page.url = "https://www.example.com/a".into();
    b.page.title = "An example".into();
    b.page.place = Some((0.0, 700.0, 4000.0));
}

#[test]
fn a_page_goes_out_in_dots_and_rests_in_greys() {
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 10000", on_a_page);
    assert!(r.page_in_greys());
    let p = r.panel.borrow();
    let first = p.refreshes.iter().position(|r| {
        matches!(
            r.waveform,
            Waveform::Du | Waveform::Fast | Waveform::A2 | Waveform::Direct
        )
    });
    let grey = p
        .refreshes
        .iter()
        .rposition(|r| r.waveform == Waveform::Gl16);
    assert!(first.unwrap() < grey.unwrap(), "{:?}", p.refreshes);
    assert!(!p.game, "the panel sleeps when nothing moves");
    let sent = p.refreshes.len();
    drop(p);
    // And then nothing more is sent, however long somebody reads.
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 140000", on_a_page);
    assert!(
        r.panel.borrow().refreshes.len() <= sent + 1,
        "only the minute in the status bar"
    );
}

#[test]
fn the_menu_over_the_page_and_back() {
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 14000\nkey menu\nwait 500", on_a_page);
    assert!(r.msgs.contains(&Msg::Menu));
    assert!(!r.page_in_greys());
    // Nothing of the page is left between the rows of the menu.
    assert!(r.row(TOP + 1040).iter().all(|&v| v == 255));
    let d = tempfile::tempdir().unwrap();
    let r = run(
        d.path(),
        "wait 14000\nkey menu\nwait 500\nkey back\nwait 14000",
        on_a_page,
    );
    assert!(r.page_in_greys());
}

#[test]
fn sleep_brings_the_page_back() {
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 14000\nkey power\nwait 14000", on_a_page);
    assert!(r.page_in_greys());
    let p = r.panel.borrow();
    assert!(
        p.refreshes
            .iter()
            .filter(|r| r.full && r.waveform == Waveform::Gc16 && r.rect.h == 1200)
            .count()
            >= 2
    );
}

#[test]
fn pages_turn_but_not_under_rosies_quick_settings() {
    let turns = |script: &str| {
        let d = tempfile::tempdir().unwrap();
        let m = run(d.path(), script, on_a_page).msgs;
        m.into_iter()
            .filter(|m| matches!(m, Msg::Turn(_) | Msg::Page(..)))
            .collect::<Vec<_>>()
    };
    assert_eq!(turns("swipe 400 900 400 300"), [Msg::Turn(1)]);
    assert_eq!(turns("swipe 400 300 400 900"), [Msg::Turn(-1)]);
    assert_eq!(
        turns("key pageforward\nkey pageback"),
        [Msg::Turn(1), Msg::Turn(-1)]
    );
    // From the top edge, also from the first rows of the page, and a tap on the status bar.
    assert_eq!(
        turns("swipe 400 10 400 600\nswipe 400 116 400 700\ntap 400 20"),
        []
    );
    // The next one down is the page's again.
    assert_eq!(
        turns("swipe 400 10 400 600\nswipe 400 300 400 900"),
        [Msg::Turn(-1)]
    );
    assert_eq!(turns("tap 300 412"), [Msg::Page(300, 300)]);
}

#[test]
fn the_spot_under_a_finger() {
    let d = tempfile::tempdir().unwrap();
    // The page is white there; the touch is dark at once.
    let r = run(d.path(), "wait 14000\ntap 400 882\nwait 60", on_a_page);
    let row = r.row(882);
    assert_ne!(row[400], row[100]);
}

#[test]
fn a_field_brings_the_keyboard_and_keeps_its_rows_free() {
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 14000", |b| {
        on_a_page(b);
        b.page.editing = true;
    });
    for y in 0..675 {
        assert!(
            r.row(TOP + y)
                .iter()
                .all(|&v| v == (y / 50 % 16 * 17) as u8),
            "row {y} of the page"
        );
    }
    // Below it the keyboard: letters on white, not bands.
    assert!((850..1190).any(|y| r.row(y).contains(&0) && r.row(y).contains(&255)));
}

#[test]
fn addresses_start_and_errors() {
    let d = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(d.path().join("data")).unwrap();
    std::fs::write(
        d.path().join("data/bookmarks.tsv"),
        "https://a.test/\tFirst\nhttps://b.test/\tSecond\n",
    )
    .unwrap();
    // The start page's second bookmark.
    let r = run(d.path(), "tap 300 240\nwait 100", |_| {});
    assert!(
        r.msgs.contains(&Msg::Open("https://b.test/".into())),
        "{:?}",
        r.msgs
    );
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "tap 400 76\nwait 100", on_a_page);
    assert!(r.msgs.contains(&Msg::Edit));
    let d = tempfile::tempdir().unwrap();
    let r = run(d.path(), "wait 1000", |b| {
        on_a_page(b);
        b.page.error = Some("net::ERR_NAME_NOT_RESOLVED".into());
    });
    assert!(!r.page_in_greys());
}

/// The simulated panel with a direct mode, which it does not have by itself.
struct WithDirect(Box<dyn Display>);

impl Display for WithDirect {
    fn size(&self) -> (u32, u32) {
        self.0.size()
    }
    fn dpi(&self) -> u32 {
        self.0.dpi()
    }
    fn present(&mut self, f: &Frame, r: &[Refresh]) -> std::io::Result<()> {
        self.0.present(f, r)
    }
    fn wait_idle(&mut self, t: Duration) -> std::io::Result<()> {
        self.0.wait_idle(t)
    }
    fn caps(&mut self) -> DisplayCaps {
        DisplayCaps {
            direct: true,
            ..self.0.caps()
        }
    }
    fn game_mode(&mut self, on: bool) {
        self.0.game_mode(on)
    }
}

/// An app whose page is another picture after every turn.
struct Turning {
    app: Watched,
    file: std::path::PathBuf,
    turns: u32,
    /// How many updates had gone out at each turn.
    at: Rc<RefCell<Vec<usize>>>,
    panel: SimHandle,
}

impl RosieApp for Turning {
    type Msg = Msg;
    fn view(&mut self, cx: &Ctx) -> El<Msg> {
        self.app.view(cx)
    }
    fn update(&mut self, m: Msg, cx: &mut Ctx) -> Flow {
        if matches!(m, Msg::Turn(_)) {
            self.turns += 1;
            self.at
                .borrow_mut()
                .push(self.panel.borrow().refreshes.len());
            let shift = 50 * self.turns as usize;
            let p: Vec<u8> = (0..W * H)
                .map(|i| ((i / W + shift) / 50 % 16 * 17) as u8)
                .collect();
            paint(&self.file, W as u32, H as u32, 2 + 2 * self.turns, &p);
        }
        self.app.update(m, cx)
    }
    fn key(&mut self, k: Key, cx: &mut Ctx) -> Option<Msg> {
        self.app.key(k, cx)
    }
    fn tick(&mut self, cx: &mut Ctx) -> Option<Msg> {
        self.app.tick(cx)
    }
    fn tick_every(&self) -> Option<Duration> {
        self.app.tick_every()
    }
}

/// What went to the panel after each of `turns` turns, with these settings.
fn turned(settings: &str, turns: usize) -> Vec<Vec<Refresh>> {
    let d = tempfile::tempdir().unwrap();
    let data = d.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("settings.txt"), settings).unwrap();
    let env = AppEnv::from_lookup(|k| match k {
        "ROSIE_PLATFORM" => Some("sim".into()),
        "ROSIE_APP_DATA" => Some(data.display().to_string()),
        "ROSIE_APP_DIR" => Some(d.path().display().to_string()),
        _ => None,
    });
    let mut app = Browser::new(&env);
    let file = d.path().join("screen");
    let screen = Screen::create(&file, W as u32, H as u32).unwrap();
    paint(&file, W as u32, H as u32, 2, &picture());
    app.drew(screen);
    on_a_page(&mut app);
    let (mut platform, panel) = headless_in(d.path());
    platform.display = Box::new(WithDirect(platform.display));
    let platform = app.paper.before(platform);
    let script = format!(
        "wait 14000{}",
        "\nkey pageforward\nwait 14000".repeat(turns)
    );
    panel.borrow_mut().script = parse_script(&script).unwrap();
    let at = Rc::<RefCell<Vec<usize>>>::default();
    let app = Turning {
        app: Watched(app, Rc::default()),
        file,
        turns: 0,
        at: at.clone(),
        panel: panel.clone(),
    };
    assert_eq!(run_with(app, platform, env).unwrap(), 0);
    let p = panel.borrow();
    let mut at = at.borrow().clone();
    assert_eq!(at.len(), turns);
    at.push(p.refreshes.len());
    at.windows(2)
        .map(|w| p.refreshes[w[0]..w[1]].to_vec())
        .collect()
}

fn is_page(r: &Refresh) -> bool {
    r.rect.w == W as u32 && r.rect.h >= H as u32 / 2
}

fn is_flash(r: &Refresh) -> bool {
    r.full && r.waveform == Waveform::Gc16 && r.rect == Rect::new(0, 0, 825, 1200)
}

#[test]
fn a_page_that_was_read_turns_in_the_direct_mode() {
    let waves = |settings: &str| -> Vec<Waveform> {
        let t = turned(settings, 1).remove(0);
        t.iter()
            .filter(|r| is_page(r))
            .map(|r| r.waveform)
            .collect()
    };
    // It rests in greys, and leaves them direct: not in the slow mode for that.
    assert_eq!(waves("refresh=0"), [Waveform::Direct, Waveform::Gl16]);
    assert_eq!(waves("refresh=0\ndirect=0"), [Waveform::Du, Waveform::Gl16]);
    assert_eq!(waves("refresh=0\ngreys=1"), [Waveform::Du4, Waveform::Gl16]);
    // Off is off for what is around the page, too.
    let all = turned("direct=0", 3);
    assert!(all.iter().flatten().all(|r| r.waveform != Waveform::Direct));
}

#[test]
fn the_panel_is_driven_clean_after_so_many_pages() {
    let flashes = |settings: &str, turns| -> Vec<usize> {
        let t = turned(settings, turns);
        t.iter()
            .map(|t| t.iter().filter(|r| is_flash(r)).count())
            .collect()
    };
    assert_eq!(flashes("refresh=1", 3), [1, 1, 1]);
    assert_eq!(flashes("refresh=3", 6), [0, 0, 1, 0, 0, 1]);
    assert_eq!(flashes("refresh=0", 14), [0; 14]);
    // In place of the greys, not after them.
    let t = turned("refresh=1", 1).remove(0);
    let waves: Vec<_> = t
        .iter()
        .filter(|r| is_page(r))
        .map(|r| r.waveform)
        .collect();
    assert_eq!(waves, [Waveform::Direct, Waveform::Gc16]);
}

#[test]
fn settings_and_the_way_back() {
    let d = tempfile::tempdir().unwrap();
    let r = run(
        d.path(),
        "wait 14000\nkey menu\nwait 200\ntap 300 330\nwait 1000",
        on_a_page,
    );
    assert!(r.msgs.contains(&Msg::Panel), "{:?}", r.msgs);
    let d = tempfile::tempdir().unwrap();
    let r = run(
        d.path(),
        "wait 14000\nkey menu\nwait 200\ntap 300 420\nwait 1000",
        on_a_page,
    );
    assert!(r.msgs.contains(&Msg::Reading), "{:?}", r.msgs);
    // Back twice: the menu, then the page.
    let d = tempfile::tempdir().unwrap();
    let r = run(
        d.path(),
        "wait 14000\nkey menu\nwait 200\ntap 300 420\nwait 200\nkey back\nwait 200\nkey back\nwait 14000",
        on_a_page,
    );
    assert!(r.page_in_greys());
    // "Clean the screen" leads back to the page and flashes with the page in it.
    let d = tempfile::tempdir().unwrap();
    let r = run(
        d.path(),
        "wait 14000\nkey menu\nwait 200\ntap 300 510\nwait 14000",
        on_a_page,
    );
    assert!(r.msgs.contains(&Msg::Clean), "{:?}", r.msgs);
    assert!(r.page_in_greys());
    assert!(is_flash(r.panel.borrow().refreshes.last().unwrap()));
}

#[test]
fn edges_and_keys_as_set() {
    let turns = |settings: &str, script: &str| {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("data")).unwrap();
        std::fs::write(d.path().join("data/settings.txt"), settings).unwrap();
        run(d.path(), script, on_a_page).msgs
    };
    assert_eq!(
        turns("swap_keys=1", "key pageforward\nkey pageback"),
        [Msg::Turn(-1), Msg::Turn(1)]
    );
    let taps = "tap 20 412\ntap 400 412\ntap 800 412";
    let page = |x| Msg::Page(x, 300);
    assert_eq!(turns("edges=0", taps), [page(20), page(400), page(800)]);
    assert_eq!(
        turns("edges=1", taps),
        [Msg::Turn(-1), page(400), Msg::Turn(1)]
    );
}

#[test]
fn sixty_looks_a_second_while_something_happens() {
    let every = |settings: &str| {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(d.path().join("data")).unwrap();
        std::fs::write(d.path().join("data/settings.txt"), settings).unwrap();
        let env = AppEnv::from_lookup(|k| match k {
            "ROSIE_PLATFORM" => Some("sim".into()),
            "ROSIE_APP_DATA" => Some(d.path().join("data").display().to_string()),
            _ => None,
        });
        let mut b = Browser::new(&env);
        b.page.loading = true;
        b.tick_every().unwrap().as_millis()
    };
    assert_eq!(every(""), 16);
    assert_eq!((every("motion=1"), every("motion=0")), (30, 30));
}
