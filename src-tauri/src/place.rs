//! Opens the window where it was the last time. Full screen and minimised windows are
//! not kept as such: they come back as they were before.

use serde::{Deserialize, Serialize};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        mpsc::{Sender, channel},
    },
    time::Duration,
};
use tauri::{AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, WebviewWindow};

/// The smallest usable size, as in tauri.conf.json.
const SMALLEST: (f64, f64) = (720.0, 480.0);
/// How much of the title bar has to be on a screen, to take hold of it.
const HOLD: f64 = 100.0;

/// The size does not depend on the screen's scale, the position does.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Place {
    x: i32,
    y: i32,
    width: f64,
    height: f64,
    maximized: bool,
}

#[derive(Debug, Clone, Copy)]
struct Screen {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale: f64,
}

impl From<Monitor> for Screen {
    fn from(m: Monitor) -> Self {
        let area = m.work_area();
        Self {
            x: area.position.x.into(),
            y: area.position.y.into(),
            width: area.size.width.into(),
            height: area.size.height.into(),
            scale: m.scale_factor(),
        }
    }
}

impl Place {
    /// Whether a person could reach the title bar there. A title bar may start a little
    /// above the screen, because Windows counts an invisible border.
    fn visible_on(&self, s: &Screen) -> bool {
        let (left, top) = (f64::from(self.x), f64::from(self.y));
        let shown = (left + self.width * s.scale).min(s.x + s.width) - left.max(s.x);
        shown >= HOLD && top >= s.y - 10.0 && top <= s.y + s.height - HOLD
    }

    /// The position, unless that screen is gone, and a size that fits. Without a
    /// position, the system chooses one; most likely on the first screen given.
    fn fit(&self, screens: &[Screen]) -> (Option<(i32, i32)>, (f64, f64)) {
        let there = screens.iter().find(|s| self.visible_on(s));
        let most = there.or(screens.first()).map_or((f64::MAX, f64::MAX), |s| (s.width / s.scale, s.height / s.scale));
        let size = (self.width.min(most.0).max(SMALLEST.0), self.height.min(most.1).max(SMALLEST.1));
        (there.map(|_| (self.x, self.y)), size)
    }
}

pub struct Kept {
    file: PathBuf,
    last: Mutex<Option<Place>>,
    moved: Sender<()>,
}

fn window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window("main")
}

/// `None` while the window is minimised or fills the screen.
fn look(w: &WebviewWindow) -> tauri::Result<Option<Place>> {
    let (at, size) = (w.outer_position()?, w.inner_size()?);
    // On Linux, iveq is not told of a full screen that the system's own shortcut made.
    let fills = w.current_monitor()?.is_some_and(|m| *m.size() == size);
    if w.is_minimized()? || w.is_fullscreen()? || fills {
        return Ok(None);
    }
    let size = size.to_logical::<f64>(w.scale_factor()?);
    Ok(Some(Place { x: at.x, y: at.y, width: size.width, height: size.height, maximized: w.is_maximized()? }))
}

fn put_back(w: &WebviewWindow, place: &Place) -> tauri::Result<()> {
    let first = w.primary_monitor()?;
    let screens: Vec<Screen> = first.into_iter().chain(w.available_monitors()?).map(Into::into).collect();
    let (at, (width, height)) = place.fit(&screens);
    // First the position: on another screen, the same size can mean more pixels.
    if let Some((x, y)) = at {
        w.set_position(PhysicalPosition::new(x, y))?;
    }
    w.set_size(LogicalSize::new(width, height))?;
    if place.maximized {
        w.maximize()?;
    }
    Ok(())
}

/// Puts the window back, before it is shown, and starts to keep its place.
pub fn restore(app: &AppHandle, folder: &Path) {
    let file = folder.join("window.json");
    let last = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Place>(&b).ok());
    if let (Some(w), Some(place)) = (window(app), &last)
        && let Err(e) = put_back(&w, place)
    {
        eprintln!("the window is not where it was: {e}");
    }
    let (moved, events) = channel();
    app.manage(Kept { file, last: Mutex::new(last), moved });
    let app = app.clone();
    std::thread::spawn(move || {
        while events.recv().is_ok() {
            // Moving a window makes many events.
            while events.recv_timeout(Duration::from_millis(500)).is_ok() {}
            save(&app);
        }
    });
}

/// The window was moved or resized. Saves it soon.
pub fn moved(app: &AppHandle) {
    if let Some(kept) = app.try_state::<Kept>() {
        let _ = kept.moved.send(());
    }
}

pub fn save(app: &AppHandle) {
    let (Some(kept), Some(w)) = (app.try_state::<Kept>(), window(app)) else { return };
    // Asked before taking the lock: the answer can come from a thread that waits for it.
    let Ok(Some(now)) = look(&w) else { return };
    let mut last = kept.last.lock().unwrap();
    let next = match *last {
        // The size to go back to is the one before.
        Some(before) if now.maximized => Place { maximized: true, ..before },
        _ => now,
    };
    if *last != Some(next) {
        *last = Some(next);
        let text = serde_json::to_vec(&next).expect("a place is plain data");
        if let Err(e) = std::fs::write(&kept.file, text) {
            eprintln!("the window's place was not saved: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAPTOP: Screen = Screen { x: 0.0, y: 0.0, width: 1920.0, height: 1040.0, scale: 1.0 };
    const RIGHT: Screen = Screen { x: 1920.0, y: 0.0, width: 3840.0, height: 2100.0, scale: 2.0 };
    const SMALL: Screen = Screen { x: 0.0, y: 0.0, width: 1280.0, height: 680.0, scale: 1.0 };

    fn at(x: i32, y: i32) -> Place {
        Place { x, y, width: 1100.0, height: 760.0, maximized: false }
    }

    #[test]
    fn a_window_returns_to_its_screen() {
        let both = [LAPTOP, RIGHT];
        for p in [at(100, 50), at(2500, 300), at(-8, -8), at(1500, 700), at(-900, 0)] {
            assert_eq!(p.fit(&both), (Some((p.x, p.y)), (1100.0, 760.0)), "{p:?}");
        }
        // A screen to the left has negative positions.
        let left = Screen { x: -1920.0, ..LAPTOP };
        assert_eq!(at(-1500, 20).fit(&[LAPTOP, left]).0, Some((-1500, 20)));
    }

    #[test]
    fn a_window_nobody_could_reach_opens_elsewhere() {
        // The second screen is gone; only a sliver would show; the title bar is above or below.
        for p in [at(2500, 300), at(1900, 50), at(-1050, 50), at(100, -300), at(100, 1030), at(-32000, -32000)] {
            assert_eq!(p.fit(&[LAPTOP]), (None, (1100.0, 760.0)), "{p:?}");
        }
        assert_eq!(at(0, 0).fit(&[]), (None, (1100.0, 760.0)));
    }

    #[test]
    fn the_size_is_usable_and_fits_the_screen() {
        assert_eq!(at(0, 0).fit(&[SMALL]).1, (1100.0, 680.0));
        assert_eq!(Place { width: 3000.0, height: 1500.0, ..at(2500, 0) }.fit(&[LAPTOP, RIGHT]).1, (1920.0, 1050.0));
        assert_eq!(Place { width: 0.0, height: -5.0, ..at(0, 0) }.fit(&[LAPTOP]).1, SMALLEST);
    }
}
