//! Window management: the popup's corner placement and the show/reveal
//! helpers every window shares.

use crate::config::store_str;
use crate::{OrLog, lock};
use std::sync::Mutex;
use tauri::{Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
/// The screen corner the popup is pinned to. Default is top-right.
#[derive(Clone, Copy)]
pub(crate) enum Corner {
    TopRight,
    BottomRight,
    TopLeft,
    BottomLeft,
}

/// Settings-store keys and the events the settings window broadcasts on a
/// change, as the frontend spells them (src/lib/settings.ts and
/// src/components/settings.tsx; pinned by the ts_mirror tests in lib.rs).
pub(crate) const POPUP_CORNER_KEY: &str = "popupCorner";
pub(crate) const TEXT_SIZE_KEY: &str = "textSize";
pub(crate) const TEXT_SIZE_CHANGED: &str = "text-size-changed";

/// Read the user's chosen popup corner from the settings store (default top-right).
pub(crate) fn current_corner(handle: &tauri::AppHandle) -> Corner {
    match store_str(handle, POPUP_CORNER_KEY).as_deref() {
        Some("bottom-right") => Corner::BottomRight,
        Some("top-left") => Corner::TopLeft,
        Some("bottom-left") => Corner::BottomLeft,
        _ => Corner::TopRight,
    }
}

/// The popup's HOME shape: the height bounds — on show it takes half the work
/// area's height, clamped. The conf's `minWidth`/`minHeight` are a different
/// thing: the manual-resize floor, deliberately below this home shape.
pub(crate) const POPUP_MIN_HEIGHT: f64 = 360.0;
pub(crate) const POPUP_MAX_HEIGHT: f64 = 720.0;

/// The home viewport width in CSS px, the same at every text size: the widest
/// built-in slot row (German: five labels, number badges, the Custom chip's pen
/// and its step of space) measures 535, the palette button budgets 30, card
/// chrome (float padding, border, body padding) adds 42, plus 8 for font
/// differences across platforms.
/// Re-measure when a built-in label changes (see `builtinLabels` in
/// src/lib/messages/types.ts). Must stay under the `compact` breakpoint
/// (index.css) or the home card loses its padded look. The popup window's
/// `width` in tauri.conf.json is only the pre-show placeholder.
pub(crate) const POPUP_HOME_VIEWPORT: f64 = 615.0;

/// The home width per text size — the viewport scaled by the webview zoom
/// that size applies (the ladder in src/lib/text-size.ts, pinned by a
/// ts_mirror test), so the popup looks the same at every size and in every
/// locale.
fn home_width_for(size: Option<&str>) -> f64 {
    let zoom = match size {
        Some("small") => ZOOM_SMALL,
        Some("large") => ZOOM_LARGE,
        _ => 1.0,
    };
    (POPUP_HOME_VIEWPORT * zoom).ceil()
}

pub(crate) const ZOOM_SMALL: f64 = 0.9;
pub(crate) const ZOOM_LARGE: f64 = 1.15;

/// `home_width_for` keyed by the stored text size (the summon path — by show
/// time any settings write has landed).
fn popup_home_width(handle: &tauri::AppHandle) -> f64 {
    home_width_for(store_str(handle, TEXT_SIZE_KEY).as_deref())
}

/// While the popup is visible, a text-size change re-fits it immediately: the
/// width snaps to the new size's home width the moment the webviews apply
/// their zoom. The new size rides in the event's payload — the store write
/// may still be in flight when the event lands. Height and position are kept
/// (for right-side corners the right edge stays pinned), so a dragged popup
/// is not yanked back home.
pub(crate) fn follow_text_size(app: &tauri::App) {
    use tauri::Listener;

    let handle = app.handle().clone();
    app.listen(TEXT_SIZE_CHANGED, move |event| {
        let Some(popup) = handle.get_webview_window("popup") else {
            return;
        };
        // Filling the screen, it has a size of its own to go back to.
        if !popup.is_visible().unwrap_or(false) || lock(&POPUP_HOME).is_some() {
            return;
        }
        let width_logical = serde_json::from_str::<String>(event.payload())
            .map(|size| home_width_for(Some(&size)))
            .unwrap_or_else(|_| popup_home_width(&handle));
        let scale = popup.scale_factor().unwrap_or(1.0);
        let width = (width_logical * scale) as u32;
        let Ok(outer) = popup.outer_size() else {
            return;
        };
        if width == outer.width {
            return;
        }
        if matches!(
            current_corner(&handle),
            Corner::TopRight | Corner::BottomRight
        ) && let Ok(position) = popup.outer_position()
        {
            let dx = outer.width as i32 - width as i32;
            popup
                .set_position(PhysicalPosition::new(position.x + dx, position.y))
                .or_log("popup: text-size reposition");
        }
        popup
            .set_size(PhysicalSize::new(width, outer.height))
            .or_log("popup: text-size resize");
    });
}

/// macOS: whether `window` is on the desktop (Space) the user is on right
/// now. A window that is on show may be on another one, where the user left
/// it. AppKit is asked on the main thread — at once, where this is it — and
/// where it does not say, the window counts as here.
#[cfg(target_os = "macos")]
fn on_active_space(window: &WebviewWindow) -> bool {
    let (answer, heard) = std::sync::mpsc::channel();
    let asked = window.clone();
    window
        .run_on_main_thread(move || {
            let here = asked.ns_window().map(|ns_window| {
                // SAFETY: the pointer is this window's own NSWindow, which
                // lives for as long as the window does.
                unsafe { &*ns_window.cast::<objc2_app_kit::NSWindow>() }.isOnActiveSpace()
            });
            answer.send(here).or_log("say which Space a window is on");
        })
        .or_log(&format!("{}: ask on the main thread", window.label()));
    heard.recv().ok().and_then(Result::ok).unwrap_or(true)
}

/// Windows: bring `window` to the virtual desktop the user is on, before it
/// is shown or focused. A window is on one desktop there, and showing it where
/// it is takes the user back to that one. The desktop the user is on is that
/// of the window in front; where that one is on none — after the tray's menu
/// it is the tray icon's own hidden window — the window is left where it is,
/// and Windows takes the user to it.
///
/// It is done on a thread of its own, and is done when this comes back. On
/// the main thread the system can refuse it (`RPC_E_CANTCALLOUT_ININPUTSYNCCALL`):
/// COM makes no call to another process, here the shell, from a thread that is
/// in the middle of answering another program's message.
#[cfg(windows)]
fn come_to_current_desktop(window: &WebviewWindow) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    };
    use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    fn bring(hwnd: HWND) -> windows::core::Result<()> {
        // SAFETY: COM is set up on the thread this runs on, and the handles are
        // a window's of this app and the one Windows names as in front.
        unsafe {
            let desktops: IVirtualDesktopManager =
                CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)?;
            if desktops.IsWindowOnCurrentVirtualDesktop(hwnd)?.as_bool() {
                return Ok(());
            }
            let here = desktops.GetWindowDesktopId(GetForegroundWindow())?;
            desktops.MoveWindowToDesktop(hwnd, &here)
        }
    }

    let Ok(hwnd) = window.hwnd() else {
        return;
    };
    // A handle is a number to every thread; only its type is not sent to one.
    let handle = hwnd.0 as usize;
    let brought = std::thread::spawn(move || {
        // SAFETY: the thread is new, and what it sets up it takes down again,
        // after `bring` has let go of all it asked COM for.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let brought = bring(HWND(handle as *mut _));
            CoUninitialize();
            brought
        }
    })
    .join();
    // A panic in there is in the log already, by the panic hook.
    if let Ok(brought) = brought {
        brought.or_log(&format!(
            "{}: come to the desktop the user is on",
            window.label()
        ));
    }
}

/// Windows: have the system let this app bring `window` to the front, ahead
/// of the request. It lets no app do that while the user is in another one —
/// unless the last input was that app's own — and has the window's button on
/// the taskbar ask for attention instead, in red and for seconds. So this app
/// sends an input of its own that does nothing: a mouse event without a move
/// and without a button. tao has a way as well, but only once it has been
/// refused: it presses Alt, which the program in front gets to hear.
#[cfg(windows)]
fn allow_to_front(window: &WebviewWindow) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT, INPUT_MOUSE, SendInput};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

    // On the main thread, where the request for the front is made next.
    window
        .run_on_main_thread(|| {
            let nothing = INPUT {
                r#type: INPUT_MOUSE,
                ..Default::default()
            };
            let mut in_front = 0;
            // SAFETY: the process is written to a number of ours, and the input
            // is read from an array that outlives the call.
            unsafe {
                GetWindowThreadProcessId(GetForegroundWindow(), Some(&raw mut in_front));
                if in_front != std::process::id() {
                    SendInput(&[nothing], size_of::<INPUT>() as i32);
                }
            }
        })
        .or_log(&format!("{}: ask on the main thread", window.label()));
}

/// Show `window` on the desktop the user is on right now, focused.
///
/// macOS pins it there: a window is on the Space where it was last asked for,
/// and on no other. One that is on show on another Space is taken from there
/// first — shown where it is, it would stay there. And a hidden window keeps
/// its previous Space assignment, so a plain `show` could surface it on the
/// wrong desktop; joining all Spaces just for the instant of `show` moves it
/// to the active one, and dropping the flag right after keeps it from
/// following the user to other desktops (it would resurface behind whatever
/// is already there).
///
/// Linux moves it to the workspace the user is on: see
/// `show_with_server_time`.
///
/// Windows moves it to the virtual desktop the user is on: see
/// `come_to_current_desktop`. Hiding a window and showing it again at once
/// does not do it there — it comes back on the desktop it was on, as was seen
/// on Windows 11 (2026-12), and only shown some 50 ms later on the one the
/// user is on; a wait is no way to place a window.
///
/// The popup has its button on the taskbar, and is listed where windows are
/// (no `skipTaskbar` in tauri.conf.json). Without one, Windows shows it on
/// every virtual desktop at once, and on GNOME it is in no window list and
/// Tiling Assistant — Ubuntu's default since 23.10, which takes over
/// Super+←/→ there — refuses to tile it (`tile()` in its
/// tilingWindowManager.js returns on `is_skip_taskbar()`).
pub(crate) fn show_on_active_space(window: &WebviewWindow) {
    let label = window.label();
    #[cfg(target_os = "macos")]
    if window.is_visible().unwrap_or(false) && !on_active_space(window) {
        window
            .hide()
            .or_log(&format!("{label}: leaving the Space it was on"));
    }
    #[cfg(windows)]
    come_to_current_desktop(window);
    #[cfg(target_os = "macos")]
    window
        .set_visible_on_all_workspaces(true)
        .or_log(&format!("{label}: joining all Spaces for show"));
    // Focused, so Escape and the popup's number-key slots work right away.
    // Linux does both at once, ahead of the show below: see there.
    #[cfg(target_os = "linux")]
    show_with_server_time(window);
    window.show().or_log(&format!("{label}: show"));
    #[cfg(windows)]
    allow_to_front(window);
    #[cfg(not(target_os = "linux"))]
    window.set_focus().or_log(&format!("{label}: focus"));
    #[cfg(target_os = "macos")]
    window
        .set_visible_on_all_workspaces(false)
        .or_log(&format!("{label}: pinning to the active Space"));
}

/// Linux: show `window` with the keyboard, by a *fresh* X server timestamp.
///
/// Mutter's focus-stealing prevention compares the time a window brings with
/// the active window's — current, the user just pressed Ctrl+C+C there, or
/// chose from the tray's menu — and gives the keyboard to the later one. The
/// other is only flagged "demands attention": on the screen, and deaf. The
/// time GTK would bring by itself is that of the last input *this app's*
/// windows saw, stale or none for a background agent. One read from the X
/// server *now* always wins.
///
/// Four steps, in an order that counts:
///
/// - The time is written on the window before it is shown: Mutter reads it as
///   the window appears. GTK writes it only as it realizes a window, which
///   for one that was on the screen before was long ago.
/// - The window is let take the keyboard. tao keeps one that is configured
///   without `focus`, as the popup is, from taking it until it has been drawn
///   once, and what it is offered before that is lost.
/// - It is shown here, by GTK, and not by tao's `show`, which only puts that
///   in a queue: asked for on the main thread, as from the tray's menu, it
///   would come after the last step.
/// - It is presented, which asks for the keyboard — but only for a window that
///   is on the screen: a hidden one GTK shows, and asks for nothing.
///
/// Under a native-Wayland GDK backend there is no X window to timestamp, and
/// the compositor decides by itself. GTK calls must happen on the main thread;
/// the capture handler runs on a worker, hence the dispatch.
#[cfg(target_os = "linux")]
fn show_with_server_time(window: &WebviewWindow) {
    use gtk::glib::object::Cast;
    use gtk::glib::translate::ToGlibPtr;
    use gtk::prelude::{GtkWindowExt, WidgetExt};

    let shown = window.clone();
    window
        .run_on_main_thread(move || {
            let Ok(gtk_window) = shown.gtk_window() else {
                return;
            };
            if !gtk_window.is_realized() {
                // Never shown yet: its X window is made here, to be timestamped.
                gtk_window.realize();
            }
            let x11 = gtk_window
                .window()
                .and_then(|window| window.downcast::<gdkx11::X11Window>().ok());
            let time = x11.map_or(0, |x11| {
                if !gtk_window.is_visible() {
                    // Its place is asked for here as well. GTK leaves out a
                    // move to the place it asked for last, not knowing that
                    // the user has moved the window from there since.
                    let (x, y) = gtk_window.position();
                    x11.upcast_ref::<gtk::gdk::Window>().move_(x, y);
                }
                // A window left on another workspace comes to this one:
                // presented where it is, it would take the user back there.
                x11.move_to_current_desktop();
                // SAFETY: the X window is there, realized above, and this is the
                // main thread.
                let time = unsafe { gdkx11::ffi::gdk_x11_get_server_time(x11.to_glib_none().0) };
                x11.set_user_time(time);
                time
            });
            gtk_window.set_accept_focus(true);
            gtk_window.show_all();
            gtk_window.present_with_time(time);
        })
        .or_log(&format!("{}: dispatching show", window.label()));
}

/// The monitor the user is working on right now (the one with the cursor).
///
/// Windows reports the cursor and looks a monitor up in one physical space.
/// macOS and Linux look it up in logical points, yet tao (0.35) hands the
/// cursor back scaled by the primary monitor's factor — on a Retina primary a
/// cursor outside the top-left quarter then lands on another monitor, or on
/// none. Undo that scaling before asking.
pub(crate) fn monitor_at_cursor(handle: &tauri::AppHandle) -> Option<tauri::Monitor> {
    let cursor = handle.cursor_position().ok()?;
    let scale = if cfg!(windows) {
        1.0
    } else {
        handle.primary_monitor().ok().flatten()?.scale_factor()
    };
    handle
        .monitor_from_point(cursor.x / scale, cursor.y / scale)
        .ok()
        .flatten()
}

/// Move `window` to a point of `monitor`'s own physical space — what its
/// `work_area` is measured in. macOS turns a physical position into points
/// with the scale of the display the window is on *now*, which is wrong the
/// moment the target display has another one; points are the same on every
/// display there, so that is what it gets. Elsewhere physical pixels are the
/// shared space.
fn place(window: &WebviewWindow, monitor: &tauri::Monitor, x: i32, y: i32) -> tauri::Result<()> {
    let position = PhysicalPosition::new(x, y);
    if cfg!(target_os = "macos") {
        window.set_position(position.to_logical::<f64>(monitor.scale_factor()))
    } else {
        window.set_position(position)
    }
}

/// Bring a minimized window back to its size. `show` alone does not: on
/// Windows a minimized window still counts as visible, so showing it changes
/// nothing and focusing it is skipped.
fn restore(window: &WebviewWindow) {
    window
        .unminimize()
        .or_log(&format!("{}: restore", window.label()));
}

/// The monitor the window in front was on as the trigger was pulled.
fn monitor_of(
    handle: &tauri::AppHandle,
    front: copycopy::WindowPlacement,
) -> Option<tauri::Monitor> {
    let monitors = handle.available_monitors().ok()?;
    let edges: Vec<Edges> = monitors
        .iter()
        .map(|monitor| {
            // One unit for all of them: macOS and GTK have one, which Tauri
            // multiplies by each monitor's own scale.
            let scale = if cfg!(windows) {
                1.0
            } else {
                monitor.scale_factor()
            };
            let left = f64::from(monitor.position().x) / scale;
            let top = f64::from(monitor.position().y) / scale;
            Edges {
                left,
                top,
                right: left + f64::from(monitor.size().width) / scale,
                bottom: top + f64::from(monitor.size().height) / scale,
            }
        })
        .collect();
    let index = monitor_index(&edges, front)?;
    monitors.into_iter().nth(index)
}

/// Where a monitor begins and ends, in a unit all monitors share.
#[derive(Clone, Copy)]
struct Edges {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
}

/// Which of `monitors` holds the centre of the window in front, or is nearest
/// to it. The unit copycopy has the window in need not be theirs — on GNOME
/// it is up to a setting — so what is asked is how far across and down the
/// whole of the desktop the centre lies, which is the same in any unit.
fn monitor_index(monitors: &[Edges], front: copycopy::WindowPlacement) -> Option<usize> {
    let all = monitors.iter().copied().reduce(|a, b| Edges {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    })?;
    let centre = |start: i32, length: i32| f64::from(start) + f64::from(length) / 2.0;
    let copycopy::WindowPlacement { window, desktop } = front;
    let across = centre(window.x - desktop.x, window.width) / f64::from(desktop.width);
    let down = centre(window.y - desktop.y, window.height) / f64::from(desktop.height);
    let x = all.left + across * (all.right - all.left);
    let y = all.top + down * (all.bottom - all.top);
    let distance = |monitor: &Edges| {
        let beside = (monitor.left - x).max(x - monitor.right).max(0.0);
        let above = (monitor.top - y).max(y - monitor.bottom).max(0.0);
        beside.hypot(above)
    };
    (0..monitors.len()).min_by(|&a, &b| distance(&monitors[a]).total_cmp(&distance(&monitors[b])))
}

/// Whether `window` is on `monitor`. Where the system does not say which one
/// it is on, it counts as being there: a window is not moved on a guess.
fn on_monitor(window: &WebviewWindow, monitor: &tauri::Monitor) -> bool {
    window
        .current_monitor()
        .ok()
        .flatten()
        .is_none_or(|current| {
            current.position() == monitor.position() && current.size() == monitor.size()
        })
}

/// Show the popup pinned to the user's chosen corner of `monitor`'s work area
/// — the monitor the user is working on, else the primary one. A fixed corner
/// is predictable and never clipped — a calmer fit than chasing the pointer or
/// the (not-yet-reliable) text selection.
fn show_popup_in_corner(
    handle: &tauri::AppHandle,
    popup: &WebviewWindow,
    corner: Corner,
    monitor: Option<tauri::Monitor>,
) {
    let monitor = monitor.or_else(|| handle.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        show_on_active_space(popup);
        return;
    };
    // Where it was before it filled another screen is no place to go back to.
    if lock(&POPUP_HOME).take().is_some() {
        sync_popup_float(handle, None);
    }

    // Derive the popup's physical size from its logical size: `outer_size` is
    // unreliable for a window that has not been shown yet (notably on macOS).
    let scale = monitor.scale_factor();

    // Pin within the work area (excludes Dock / taskbar / menu bar).
    let area = monitor.work_area();
    let area_height_logical = f64::from(area.size.height) / scale;

    // The home shape: fixed width, half the work area's height, clamped —
    // adapts to the display instead of hardcoding one laptop's idea of
    // "enough". Reading bigger is the user's own move: drag an edge, and the
    // panel keeps that size for as long as it stays visible.
    let height_logical = (area_height_logical / 2.0).clamp(POPUP_MIN_HEIGHT, POPUP_MAX_HEIGHT);
    let area_width_logical = f64::from(area.size.width) / scale;
    let width_logical = popup_home_width(handle).min(area_width_logical);
    popup
        .set_size(tauri::LogicalSize::new(width_logical, height_logical))
        .or_log("popup: set size");
    // Flush against the work area: the webview's own compact-size padding
    // (popup.tsx's `max-compact:p-2`) is the only visible gap — exactly where
    // the OS would stop the panel if the user dragged it into the corner.
    let w = (width_logical * scale) as i32;
    let h = (height_logical * scale) as i32;
    let left = area.position.x;
    let right = area.position.x + area.size.width as i32 - w;
    let top = area.position.y;
    let bottom = area.position.y + area.size.height as i32 - h;

    let (x, y) = match corner {
        Corner::TopRight => (right, top),
        Corner::BottomRight => (right, bottom),
        Corner::TopLeft => (left, top),
        Corner::BottomLeft => (left, bottom),
    };

    place(popup, &monitor, x, y).or_log("popup: set corner position");
    show_on_active_space(popup);
}

/// Bring the popup to the user: to the desktop they are on, and to the screen
/// they are working on. That is the screen of the window in front as the
/// trigger was pulled (`front`, copycopy's word for where it was), never the
/// pointer's, which may rest anywhere; only where nothing says where that
/// window was — the tray's menu, a window that could not be read — is the
/// pointer's screen taken.
///
/// A hidden popup opens fresh at its home corner (and home shape), and so
/// does one that is on show on another screen than the trigger's. One that is
/// on that screen is only raised and re-focused — wherever the user dragged
/// or resized this PiP-style panel is where it stays, and a new capture must
/// never yank it back.
pub(crate) fn summon_popup(
    handle: &tauri::AppHandle,
    corner: Corner,
    front: Option<copycopy::WindowPlacement>,
) {
    let Some(popup) = handle.get_webview_window("popup") else {
        log::warn!("popup window not found");
        return;
    };
    let asked = front.and_then(|front| monitor_of(handle, front));
    log::debug!(
        "popup: the window in front was at {front:?}, on {:?}",
        asked.as_ref().and_then(|monitor| monitor.name())
    );
    let there = asked.as_ref().is_none_or(|asked| on_monitor(&popup, asked));
    if popup.is_visible().unwrap_or(false) && there {
        restore(&popup);
        show_on_active_space(&popup);
    } else {
        let monitor = asked.or_else(|| monitor_at_cursor(handle));
        show_popup_in_corner(handle, &popup, corner, monitor);
    }
}

/// Re-show the popup (the last result is still in the frontend's memory).
/// Lets the user bring back a closed result from the tray menu without
/// copying again; if it's already visible, this just re-focuses it.
pub(crate) fn reveal_popup(handle: &tauri::AppHandle) {
    summon_popup(handle, current_corner(handle), None);
}

/// Open (and focus) the About window. Invoked from the popup's update hint.
#[tauri::command]
pub(crate) fn open_about(app: tauri::AppHandle) {
    reveal_window(&app, "about");
}

/// Center `window` on the monitor the user is currently on (where the cursor is),
/// so it opens where they are working — not back on whatever display it was last
/// shown. Falls back to the platform's own centering.
pub(crate) fn center_on_active_monitor(handle: &tauri::AppHandle, window: &WebviewWindow) {
    let label = window.label();
    let monitor = monitor_at_cursor(handle)
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| handle.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        window
            .center()
            .or_log(&format!("{label}: center (no monitor found)"));
        return;
    };
    let (Ok(outer), Ok(inner), Ok(scale)) = (
        window.outer_size(),
        window.inner_size(),
        window.scale_factor(),
    ) else {
        window
            .center()
            .or_log(&format!("{label}: center (size unknown)"));
        return;
    };
    if outer.width == 0 || outer.height == 0 {
        window
            .center()
            .or_log(&format!("{label}: center (zero size)"));
        return;
    }
    // Measured in logical units: the window's sizes come in the scale of the
    // display it is on now, the work area in the target monitor's.
    let outer = outer.to_logical::<f64>(scale);
    let inner = inner.to_logical::<f64>(scale);
    let monitor_scale = monitor.scale_factor();
    let area = monitor.work_area();
    let area_size = area.size.to_logical::<f64>(monitor_scale);
    // A window taller than the work area (the settings default on a short
    // monitor) is shrunk to fit, never grown — a user's own resize survives.
    // `set_size` sets the inner size, so the frame comes off the height that
    // fits: handed the outer size, the window would grow by its frame on
    // every reveal.
    let mut height = outer.height;
    if height > area_size.height {
        height = area_size.height;
        let frame = outer.height - inner.height;
        window
            .set_size(tauri::LogicalSize::new(inner.width, height - frame))
            .or_log(&format!("{label}: clamp to work area"));
    }
    let x = area.position.x + ((area_size.width - outer.width) / 2.0 * monitor_scale) as i32;
    let y = area.position.y + ((area_size.height - height) / 2.0 * monitor_scale) as i32;
    place(window, &monitor, x, y).or_log(&format!("{label}: set centered position"));
}

/// Whether a URL is one of the app's own pages: the bundled frontend
/// (`tauri://localhost`, or `http://tauri.localhost` on Windows), the dev
/// server in a dev build, and `about:` (`about:blank`, `about:srcdoc` — pages
/// with no origin of their own).
fn is_app_url(url: &tauri::Url) -> bool {
    let host = url.host_str();
    match url.scheme() {
        "about" | "tauri" => true,
        "http" | "https" => {
            host == Some("tauri.localhost") || (cfg!(dev) && host == Some("localhost"))
        }
        _ => false,
    }
}

/// Keeps every webview on the app's own pages. Nothing in the app navigates
/// anywhere else — links go to the system browser — but a webview's own
/// gestures would (the context menu's Open Link, a middle click), and a page
/// loaded into the popup keeps receiving every capture made after it.
pub(crate) fn stay_on_app_pages() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("stay-on-app-pages")
        .on_navigation(|webview, url| {
            let allowed = is_app_url(url);
            if !allowed {
                // The scheme only: the rest may quote what the user copied.
                log::warn!(
                    "{}: refused to navigate away from the app ({}:)",
                    webview.label(),
                    url.scheme()
                );
            }
            allowed
        })
        .build()
}

/// The events a dialog window's webview hears when it comes on screen and when
/// it leaves (mirrored by useWindowOpen in src/lib/use-tauri-event.ts).
pub(crate) const WINDOW_OPENED: &str = "window-opened";
pub(crate) const WINDOW_CLOSED: &str = "window-closed";

/// ZenCopy's dialog windows. While any of them is visible, the popup's
/// always-on-top is suspended so they can stack above it naturally.
const DIALOG_LABELS: [&str; 2] = ["settings", "about"];

/// Where the popup was and how large, while it fills the screen for a diagram
/// to be looked at.
static POPUP_HOME: Mutex<Option<(PhysicalPosition<i32>, PhysicalSize<u32>)>> = Mutex::new(None);

/// Let the popup fill the screen it is on — its work area, so the taskbar, the
/// Dock and the menu bar stay — or take it back to where it was. Filling the
/// screen it does not float: whatever else is brought up there has to come
/// out on top. Not the system's own maximizing, which macOS spends a third of
/// a second on while the page stands still; a popup the user has maximized is
/// as large as it gets, and stays so.
#[tauri::command]
pub(crate) fn expand_popup(app: tauri::AppHandle, expanded: bool) {
    let Some(popup) = app.get_webview_window("popup") else {
        return;
    };
    let Ok(Some(monitor)) = popup.current_monitor() else {
        log::warn!("popup: on no monitor, whose screen it could fill");
        return;
    };
    let (position, size) = if expanded {
        let mut home = lock(&POPUP_HOME);
        if home.is_some() || popup.is_maximized().unwrap_or(false) {
            return;
        }
        let (Ok(position), Ok(size)) = (popup.outer_position(), popup.outer_size()) else {
            return;
        };
        *home = Some((position, size));
        let area = monitor.work_area();
        (area.position, area.size)
    } else if let Some(home) = lock(&POPUP_HOME).take() {
        home
    } else {
        return;
    };
    popup.set_size(size).or_log("popup: set size");
    place(&popup, &monitor, position.x, position.y).or_log("popup: set position");
    sync_popup_float(&app, None);
}

/// One rule, one place: the popup floats above everything (a PiP panel)
/// unless it fills the screen itself or one of our own dialogs is on it.
/// Called as the popup grows and shrinks (expand_popup), after a dialog shows
/// (reveal_window) and as one closes (conceal_window), which names it in
/// `closing`: its hide has been asked for, but on Linux it lands only once
/// the event loop turns, so the window still reads as visible.
fn sync_popup_float(handle: &tauri::AppHandle, closing: Option<&str>) {
    let dialog_open = DIALOG_LABELS.iter().any(|label| {
        Some(*label) != closing
            && handle
                .get_webview_window(label)
                .is_some_and(|w| w.is_visible().unwrap_or(false))
    });
    if let Some(popup) = handle.get_webview_window("popup") {
        popup
            .set_always_on_top(!dialog_open && lock(&POPUP_HOME).is_none())
            .or_log("popup: set always-on-top");
    }
}

/// Reveal a window on the active monitor and focus it (settings / about).
pub(crate) fn reveal_window(handle: &tauri::AppHandle, label: &str) {
    if let Some(window) = handle.get_webview_window(label) {
        // First, so the centering measures the window and not its icon.
        restore(&window);
        center_on_active_monitor(handle, &window);
        show_on_active_space(&window);
        // Tell the webview it is on screen (the twin of `window-closed`):
        // these windows exist hidden from launch, and what they would load or
        // tick over waits for this (useWindowOpen in use-tauri-event.ts).
        window
            .emit_to(label, WINDOW_OPENED, ())
            .or_log(&format!("{label}: emit {WINDOW_OPENED}"));
        // A dialog must never sit underneath the floating popup.
        sync_popup_float(handle, None);
    }
}

/// Take a window off the screen instead of closing it (the twin of
/// reveal_window): a tray-resident app hides its windows rather than
/// destroying them, so they can always be reopened.
pub(crate) fn conceal_window(window: &tauri::Window) {
    let label = window.label();
    window.hide().or_log(&format!("{label}: hide on close"));
    // Tell the webview its session just ended: a hidden window keeps its
    // React state, so transient feedback (a "saved" confirmation) must be
    // dropped now or it would still be on screen at the next open. Minimize
    // and app-hide stay silent on purpose — the window is still "open" then.
    window
        .emit_to(label, WINDOW_CLOSED, ())
        .or_log(&format!("{label}: emit {WINDOW_CLOSED}"));
    // A dialog is leaving the screen — the popup's float may resume.
    if DIALOG_LABELS.contains(&label) {
        sync_popup_float(window.app_handle(), Some(label));
    }
}

/// The event the settings window hears when it is opened for one of its
/// tabs (mirrored in src/components/settings.tsx; pinned by a ts_mirror test
/// in lib.rs).
pub(crate) const SETTINGS_TAB: &str = "settings-tab";

/// Open (and focus) the settings window — on `tab`, where the popup asks for
/// one: its settings icon opens the window as it was left, and the same icon
/// marked for a problem opens the tab that says what the problem is.
#[tauri::command]
pub(crate) fn open_settings(app: tauri::AppHandle, tab: Option<String>) {
    reveal_window(&app, "settings");
    if let Some(tab) = tab {
        app.emit_to("settings", SETTINGS_TAB, tab)
            .or_log("emit settings-tab");
    }
}

#[cfg(test)]
mod tests {
    use super::is_app_url;

    /// The guard must let the app load itself on every platform — a wrong
    /// "no" here is a blank window — and nothing else.
    #[test]
    fn only_the_app_s_own_pages_may_load() {
        let allowed = |url: &str| is_app_url(&url.parse().expect("a URL"));
        for url in [
            "tauri://localhost/",
            "tauri://localhost/index.html",
            "http://tauri.localhost/",
            "https://tauri.localhost/assets/popup.js",
            "about:srcdoc",
            "about:blank",
        ] {
            assert!(allowed(url), "{url} is the app");
        }
        for url in [
            "https://example.com/",
            "http://example.com/",
            "https://tauri.localhost.example.com/",
            "file:///etc/passwd",
            "data:text/html,<p>hi",
        ] {
            assert!(!allowed(url), "{url} is not the app");
        }
        // The dev server is the app in a dev build only.
        assert_eq!(allowed("http://localhost:1420/"), cfg!(dev));
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;
    use copycopy::{Rect, WindowPlacement};

    fn rect([x, y, width, height]: [i32; 4]) -> Rect {
        Rect {
            x,
            y,
            width,
            height,
        }
    }

    /// The monitor a window is on, of those that begin at `x`, `y` and are so
    /// wide and high.
    fn found(monitors: &[[f64; 4]], window: [i32; 4], desktop: [i32; 4]) -> Option<usize> {
        let edges: Vec<Edges> = monitors
            .iter()
            .map(|&[left, top, width, height]| Edges {
                left,
                top,
                right: left + width,
                bottom: top + height,
            })
            .collect();
        let front = WindowPlacement {
            window: rect(window),
            desktop: rect(desktop),
        };
        monitor_index(&edges, front)
    }

    /// GNOME with a monitor of 3840x2160 at scale 2 and one of 1920x1080 to its
    /// right, the window on the second: GTK's unit is GNOME's own in the
    /// logical layout, and half of it in the physical one.
    #[test]
    fn the_unit_the_window_comes_in_does_not_matter() {
        let logical = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 1920.0, 1080.0]];
        let there = found(&logical, [2400, 270, 960, 540], [0, 0, 3840, 1080]);
        assert_eq!(there, Some(1));
        let physical = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 960.0, 540.0]];
        let there = found(&physical, [4320, 270, 480, 270], [0, 0, 5760, 2160]);
        assert_eq!(there, Some(1));
    }

    #[test]
    fn a_monitor_above_the_main_one_is_found() {
        let monitors = [[0.0, 0.0, 1800.0, 1169.0], [-66.0, -1200.0, 1920.0, 1200.0]];
        let there = found(
            &monitors,
            [-66, -1170, 1920, 1170],
            [-66, -1200, 1920, 2369],
        );
        assert_eq!(there, Some(1));
    }

    #[test]
    fn a_window_whose_centre_is_on_no_monitor_is_on_the_nearest() {
        let monitors = [[0.0, 0.0, 1920.0, 1080.0], [1920.0, 0.0, 1280.0, 1024.0]];
        let there = found(&monitors, [2400, 900, 600, 400], [0, 0, 3200, 1080]);
        assert_eq!(there, Some(1));
    }
}
