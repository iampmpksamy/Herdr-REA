//! Where the window was: its size, its place on which display, and whether it
//! was maximized or full screen. Kept in `window.json` so the next start opens
//! it the same way.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Bounds, DisplayId, Pixels, Task, Window, WindowBounds, point, px, size};
use serde::{Deserialize, Serialize};

/// The first start's size.
const FIRST: (f32, f32) = (1280.0, 820.0);
/// Writes wait for a drag or resize to settle.
const SETTLE: Duration = Duration::from_millis(400);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State {
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Place {
    state: State,
    /// x, y, width, height of the window when not maximized (what un-maximizing
    /// goes back to), in the display's coordinates.
    bounds: [f32; 4],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    display: Option<String>,
}

thread_local! {
    /// The place now, as last seen; written to disk once it settles.
    static NOW: RefCell<Option<Place>> = RefCell::new(load());
}

fn path() -> PathBuf {
    crate::mods::app_dir().join("window.json")
}

fn load() -> Option<Place> {
    std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok())
}

fn uuid(d: &dyn gpui::PlatformDisplay) -> Option<String> {
    d.uuid().ok().map(|u| u.to_string())
}

/// How to open the window: last time's place if its display is still there and
/// the window's corner is on it, else last time's size centered; maximized or
/// full screen as it was. Linux: always centered (Wayland doesn't let a window
/// place itself, and X11 window managers shift it by their frame each time).
pub fn initial(cx: &App) -> (WindowBounds, Option<DisplayId>) {
    let Some(p) = NOW.with(|n| n.borrow().clone()) else {
        let (w, h) = fit(FIRST.0, FIRST.1, screen_size(None, cx));
        return (WindowBounds::Windowed(Bounds::centered(None, size(px(w), px(h)), cx)), None);
    };
    let [x, y, w, h] = p.bounds;
    let display = p.display.as_deref().and_then(|want| cx.displays().into_iter().find(|d| uuid(d.as_ref()).as_deref() == Some(want)));
    let (w, h) = fit(w.max(480.0), h.max(320.0), screen_size(display.as_deref(), cx));
    let at = point(px(x), px(y));
    let bounds = match &display {
        Some(d) if !cfg!(target_os = "linux") && d.bounds().contains(&at) => Bounds::new(at, size(px(w), px(h))),
        _ => Bounds::centered(display.as_ref().map(|d| d.id()), size(px(w), px(h)), cx),
    };
    let wb = match p.state {
        State::Windowed => WindowBounds::Windowed(bounds),
        State::Maximized => WindowBounds::Maximized(bounds),
        State::Fullscreen => WindowBounds::Fullscreen(bounds),
    };
    (wb, display.map(|d| d.id()))
}

/// HERDR REA M06: the screen the window opens on: the remembered display, else the
/// primary one, else the first. Wayland has no primary display (GPUI returns None),
/// so without the fallback nothing limited the size there.
fn screen_size(display: Option<&dyn gpui::PlatformDisplay>, cx: &App) -> Option<(f32, f32)> {
    let size = |d: &dyn gpui::PlatformDisplay| (f32::from(d.bounds().size.width), f32::from(d.bounds().size.height));
    display.map(size)
        .or_else(|| cx.primary_display().map(|d| size(d.as_ref())))
        .or_else(|| cx.displays().first().map(|d| size(d.as_ref())))
}

/// HERDR REA M06 (Linux): a window no larger than its screen, leaving room for the panels and
/// docks the app cannot see (a 1366x768 laptop on Wayland otherwise hid the status bar
/// and Settings below the screen's edge).
fn fit(w: f32, h: f32, screen: Option<(f32, f32)>) -> (f32, f32) {
    // Linux only: Windows and macOS already keep the window on screen; their behavior is
    // unchanged (and cannot be re-checked from a Linux machine).
    if !cfg!(target_os = "linux") {
        return (w, h);
    }
    match screen {
        Some((sw, sh)) if sw > 0.0 && sh > 0.0 => (w.min((sw * 0.95).floor()), h.min((sh * 0.9).floor())),
        _ => (w, h),
    }
}

/// HERDR REA M06: Wayland reports its screens (wl_output sizes) only after the window
/// has opened, so `initial` cannot fit it there. Once a screen is known, shrink a
/// windowed window that is larger than it. Never grows a window or touches a maximized
/// or full-screen one; gives up after two seconds.
#[cfg(target_os = "linux")]
pub fn fit_once_screens_known(window: &Window, cx: &App) {
    window
        .spawn(cx, async move |cx| {
            for _ in 0..20 {
                cx.background_executor().timer(Duration::from_millis(100)).await;
                let done = cx.update(|window, cx| {
                    if window.is_maximized() || window.is_fullscreen() {
                        return true;
                    }
                    let Some(screen) = screen_size(window.display(cx).as_deref(), cx) else { return false };
                    let now = window.bounds().size;
                    let (w, h) = (f32::from(now.width), f32::from(now.height));
                    let (fw, fh) = fit(w, h, Some(screen));
                    if (fw, fh) != (w, h) {
                        window.resize(size(px(fw), px(fh)));
                    }
                    true
                });
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
}

/// Notes where the window is now; the place to write if it changed.
fn note(window: &Window, cx: &App) -> Option<Place> {
    let (state, b): (State, Bounds<Pixels>) = match window.inner_window_bounds() {
        WindowBounds::Windowed(b) => (State::Windowed, b),
        WindowBounds::Maximized(b) => (State::Maximized, b),
        WindowBounds::Fullscreen(b) => (State::Fullscreen, b),
    };
    let display = window.display(cx).and_then(|d| uuid(d.as_ref()));
    NOW.with(|n| {
        let mut n = n.borrow_mut();
        // Maximized on X11 reports the maximized size: keep the windowed one.
        let bounds = match (state, n.as_ref()) {
            (State::Windowed, _) | (_, None) => [f32::from(b.origin.x), f32::from(b.origin.y), f32::from(b.size.width), f32::from(b.size.height)],
            (_, Some(prev)) => prev.bounds,
        };
        let place = Place { state, bounds, display };
        if n.as_ref() == Some(&place) || b.size.width <= px(0.0) {
            return None;
        }
        *n = Some(place.clone());
        Some(place)
    })
}

fn write(p: &Place) {
    if let Ok(s) = serde_json::to_string_pretty(p) {
        let _ = crate::persist::write_atomic(&path(), s + "\n");
    }
}

/// After the window moved or resized: written once it settles (the task
/// replaces the last one, which cancels it).
pub fn changed(window: &Window, cx: &App) -> Option<Task<()>> {
    let p = note(window, cx)?;
    let ex = cx.background_executor().clone();
    Some(cx.background_executor().spawn(async move {
        ex.timer(SETTLE).await;
        write(&p);
    }))
}

/// Writes it now (the window is closing).
pub fn save(window: &Window, cx: &App) {
    note(window, cx);
    if let Some(p) = NOW.with(|n| n.borrow().clone()) {
        write(&p);
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[cfg(target_os = "linux")]
    #[test]
    fn the_window_fits_small_screens_and_keeps_its_size_on_large_ones() {
        // 1366x768 laptop: room left for a top panel and the status bar stays visible.
        assert_eq!(fit(1280.0, 820.0, Some((1366.0, 768.0))), (1280.0, 691.0));
        assert_eq!(fit(1280.0, 820.0, Some((1920.0, 1080.0))), (1280.0, 820.0));
        assert_eq!(fit(1280.0, 820.0, Some((1024.0, 600.0))), (972.0, 540.0));
        // Unknown screen (no displays reported yet): unchanged.
        assert_eq!(fit(1280.0, 820.0, None), (1280.0, 820.0));
        assert_eq!(fit(1280.0, 820.0, Some((0.0, 0.0))), (1280.0, 820.0));
    }
}
