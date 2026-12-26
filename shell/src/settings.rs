//! The app's own settings, `settings.txt` in its data folder: `name=value` lines.

use std::fs;
use std::path::{Path, PathBuf};

/// How large pages are drawn, per cent. The panel has 150 dots an inch where pages count
/// on 96: at 150 % a page is 550 of its pixels wide and most sites show their phone layout.
pub const SCALES: [u32; 4] = [125, 150, 175, 200];
/// The whole panel is driven clean after this many pages. 0: never.
pub const REFRESHES: [u32; 5] = [1, 3, 6, 12, 0];
/// How much darker than they are the greys of a page are shown.
pub const DARKNESSES: u8 = 3;

/// How often what moves is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Motion {
    Steady,
    Quick,
    /// Sixty pictures a second, where the reader has the time for it.
    Sixty,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::Steady, Motion::Quick, Motion::Sixty];
}

/// What the engine is started with: another value of any of it needs it started again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ForEngine {
    pub scale: u32,
    /// Do not load from the hosts in `../blocked-hosts.txt`.
    pub block: bool,
    pub pictures: bool,
    pub motion: Motion,
}

impl ForEngine {
    /// The time from one picture of the engine to the next. A page that is turned waits
    /// for the engine's clock, more than once on its way.
    pub fn frame_ms(&self) -> u32 {
        match self.motion {
            Motion::Steady => 125,
            Motion::Quick => 66,
            // The least that the engine takes.
            Motion::Sixty => 16,
        }
    }
}

/// How the page is put on the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// What moves goes in the panel's direct mode, where it has one.
    pub direct: bool,
    /// What moves is shown in four greys, not in black and white dots.
    pub greys: bool,
    pub motion: Motion,
    /// One of [`REFRESHES`].
    pub refresh: u32,
    /// Below [`DARKNESSES`].
    pub darkness: u8,
}

pub struct Settings {
    file: PathBuf,
    pub engine: ForEngine,
    /// `motion` in here is not saved: [`Settings::look`] takes the engine's.
    look: Look,
    /// A tap at the left or right edge of a page turns it.
    pub edges: bool,
    /// The page keys the other way round.
    pub swap_keys: bool,
    /// Start with the page that was open last.
    pub resume: bool,
}

impl Settings {
    pub fn load(data: &Path) -> Settings {
        let mut s = Settings {
            file: data.join("settings.txt"),
            engine: ForEngine {
                scale: 150,
                block: true,
                pictures: true,
                motion: Motion::Sixty,
            },
            look: Look {
                direct: true,
                greys: false,
                motion: Motion::Sixty,
                refresh: 3,
                darkness: 0,
            },
            edges: false,
            swap_keys: false,
            resume: false,
        };
        for line in fs::read_to_string(&s.file).unwrap_or_default().lines() {
            let Some((name, v)) = line.split_once('=') else {
                continue;
            };
            let on = v != "0";
            let n = v.parse::<u32>().ok();
            match name {
                "scale" => {
                    if let Some(n) = n.filter(|n| SCALES.contains(n)) {
                        s.engine.scale = n;
                    }
                }
                "refresh" => {
                    if let Some(n) = n.filter(|n| REFRESHES.contains(n)) {
                        s.look.refresh = n;
                    }
                }
                "darkness" => {
                    if let Some(n) = n.filter(|&n| n < DARKNESSES as u32) {
                        s.look.darkness = n as u8;
                    }
                }
                "block" => s.engine.block = on,
                "pictures" => s.engine.pictures = on,
                "motion" => {
                    if let Some(m) = n.and_then(|n| Motion::ALL.get(n as usize)) {
                        s.engine.motion = *m;
                    }
                }
                "direct" => s.look.direct = on,
                "greys" => s.look.greys = on,
                "edges" => s.edges = on,
                "swap_keys" => s.swap_keys = on,
                "resume" => s.resume = on,
                _ => {}
            }
        }
        s
    }

    pub fn look(&self) -> Look {
        Look {
            motion: self.engine.motion,
            ..self.look
        }
    }

    pub fn look_mut(&mut self) -> &mut Look {
        &mut self.look
    }

    pub fn save(&self) {
        let (e, l) = (&self.engine, &self.look);
        let values = [
            ("scale", e.scale),
            ("block", e.block.into()),
            ("pictures", e.pictures.into()),
            ("motion", e.motion as u32),
            ("direct", l.direct.into()),
            ("greys", l.greys.into()),
            ("refresh", l.refresh),
            ("darkness", l.darkness.into()),
            ("edges", self.edges.into()),
            ("swap_keys", self.swap_keys.into()),
            ("resume", self.resume.into()),
        ];
        let text: String = values.iter().map(|(n, v)| format!("{n}={v}\n")).collect();
        if let Err(e) = fs::write(&self.file, text) {
            eprintln!("chromium: {}: {e}", self.file.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_and_read() {
        let d = tempfile::tempdir().unwrap();
        let mut s = Settings::load(d.path());
        assert_eq!((s.engine.scale, s.engine.block), (150, true));
        assert!(s.look().direct && s.look().refresh == 3);
        s.engine = ForEngine {
            scale: 200,
            block: false,
            pictures: false,
            motion: Motion::Quick,
        };
        *s.look_mut() = Look {
            direct: false,
            greys: true,
            motion: Motion::Quick,
            refresh: 0,
            darkness: 2,
        };
        (s.edges, s.swap_keys, s.resume) = (true, true, true);
        s.save();
        let r = Settings::load(d.path());
        assert_eq!((r.engine, r.look()), (s.engine, s.look()));
        assert!(r.edges && r.swap_keys && r.resume);
        // A file of an earlier version, and values that are none.
        fs::write(
            d.path().join("settings.txt"),
            "scale=7\nblock=0\nrefresh=5\ndarkness=9\nmotion=3\nnonsense\n",
        )
        .unwrap();
        let s = Settings::load(d.path());
        assert_eq!((s.engine.scale, s.engine.block), (150, false));
        assert_eq!((s.look().refresh, s.look().darkness), (3, 0));
        assert_eq!(s.look().motion, Motion::Sixty);
    }
}
