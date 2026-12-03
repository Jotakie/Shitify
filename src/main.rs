// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! Shitify: the official Spotify web player (free tier, ads included) in its own
//! lean window. The page runs in WebView2, the only engine on Windows besides
//! full browsers that ships the Widevine DRM Spotify requires. The window,
//! taskbar entry and icon are this exe's own.

mod icon;
mod media_input;

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::{MemoryUsageLevel, WebContext, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};

use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindow, SetForegroundWindow, ShowWindow, SW_RESTORE,
};

const SPOTIFY_URL: &str = "https://open.spotify.com/";
const APP_ID: &str = "Shitify.Player";
const TRIM_JS: &str = include_str!("trim.js");

// WebView2 browser flags. wry's own defaults must be repeated since this replaces them.
const BROWSER_ARGS: &str = concat!(
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,",
    "Translate,MediaRouter,OptimizationHints,AutofillServerCommunication,",
    "SpareRendererForSitePerProcess,msEdgeShopping,msShowcase,EdgeCollections ",
    "--disable-domain-reliability ",
    "--disable-breakpad ",
    "--disable-smooth-scrolling ",
    "--process-per-site ",
    "--renderer-process-limit=2",
);

// Reports when the page has rendered real content (sidebar or home shelves).
const TIMING_JS: &str = r#"
(() => {
  if (location.hostname !== "open.spotify.com") return;
  const sel = '[data-testid="rootlist"] [role="row"], [data-testid="home-page"] section, [data-testid="component-shelf"]';
  const done = () => window.ipc.postMessage("ready:" + Math.round(performance.now()));
  const check = () => { if (document.querySelector(sel)) { obs.disconnect(); done(); } };
  const obs = new MutationObserver(check);
  document.addEventListener("DOMContentLoaded", () => { obs.observe(document.body, { childList: true, subtree: true }); check(); });
})();
"#;

enum UserEvent {
    Title(String),
    Ipc(String),
    PageLoaded,
    Media(media_input::MediaAction),
}

/// Tells the page whether the window is in the background (see trim.js, part 3).
fn set_background(webview: &wry::WebView, background: bool) {
    let _ = webview.evaluate_script(&format!(
        "window.__shitifyBackground && window.__shitifyBackground({background})"
    ));
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn data_dir() -> PathBuf {
    PathBuf::from(env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("Shitify")
}

/// If Shitify is already running, bring its window forward and return true.
fn focus_existing_instance() -> bool {
    unsafe {
        let name = wide("Local\\ShitifySingleInstance");
        CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false; // Mutex handle intentionally kept for the process lifetime.
        }
        if let Ok(s) = fs::read_to_string(data_dir().join("window")) {
            if let Ok(raw) = s.trim().parse::<isize>() {
                let hwnd = raw as HWND;
                if IsWindow(hwnd) != 0 {
                    if IsIconic(hwnd) != 0 {
                        ShowWindow(hwnd, SW_RESTORE);
                    }
                    SetForegroundWindow(hwnd);
                }
            }
        }
        true
    }
}

fn main() {
    let started = Instant::now();
    if focus_existing_instance() {
        return;
    }
    // Own taskbar identity: pinning pins shitify.exe with its icon, not a browser.
    unsafe {
        SetCurrentProcessExplicitAppUserModelID(wide(APP_ID).as_ptr());
    }

    let dir = data_dir();
    let _ = fs::create_dir_all(&dir);
    let timing = env::var_os("SHITIFY_TIMING").is_some();
    let debug = env::var_os("SHITIFY_DEBUG").is_some();

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let icon = Icon::from_rgba(icon::rgba(32), 32, 32).ok();
    let window = WindowBuilder::new()
        .with_title("Shitify")
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(1100.0, 720.0))
        .with_min_inner_size(LogicalSize::new(420.0, 400.0))
        .build(&event_loop)
        .expect("create window");

    {
        use tao::platform::windows::WindowExtWindows;
        let _ = fs::write(dir.join("window"), (window.hwnd() as isize).to_string());
        // Mouse button 5 and media keys work even while another window is focused.
        media_input::install(window.hwnd() as isize, event_loop.create_proxy(), UserEvent::Media);
    }

    let mut args = BROWSER_ARGS.to_string();
    // Optional: trade ~0.5 s of load time for ~80 MB less RAM.
    if env::args().any(|a| a == "--no-gpu") {
        args.push_str(" --disable-gpu");
    }
    if let Ok(extra) = env::var("SHITIFY_EXTRA_ARGS") {
        args.push(' ');
        args.push_str(&extra);
    }

    // Persistent storage: login, cache and settings survive restarts.
    let mut context = WebContext::new(Some(dir.join("webview")));
    let title_proxy = event_loop.create_proxy();
    let ipc_proxy = event_loop.create_proxy();
    let load_proxy = event_loop.create_proxy();
    let mut builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_url(SPOTIFY_URL)
        .with_background_color((18, 18, 18, 255))
        .with_initialization_script(TRIM_JS)
        .with_additional_browser_args(args)
        .with_browser_accelerator_keys(false)
        .with_document_title_changed_handler(move |t| {
            let _ = title_proxy.send_event(UserEvent::Title(t));
        })
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::Ipc(req.body().clone()));
        })
        .with_on_page_load_handler(move |ev, _| {
            if matches!(ev, wry::PageLoadEvent::Finished) {
                let _ = load_proxy.send_event(UserEvent::PageLoaded);
            }
        });
    if timing {
        builder = builder.with_initialization_script(TIMING_JS);
    }
    let mut webview = Some(builder.build(&window).expect("create webview"));
    let mut minimized = false;
    let mut focused = true;

    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            // Minimized: stop rendering entirely and let WebView2 trim memory.
            // Audio keeps playing; hidden pages are never suspended by this.
            Event::WindowEvent { event: WindowEvent::Resized(_), .. } => {
                let now = window.is_minimized();
                if now != minimized {
                    minimized = now;
                    if let Some(wv) = &webview {
                        let _ = wv.set_visible(!now);
                        let _ = wv.set_memory_usage_level(if now {
                            MemoryUsageLevel::Low
                        } else {
                            MemoryUsageLevel::Normal
                        });
                    }
                }
            }
            // Unfocused (which includes minimized): background mode in the page.
            Event::WindowEvent { event: WindowEvent::Focused(f), .. } => {
                focused = f;
                if let Some(wv) = &webview {
                    set_background(wv, !f);
                }
            }
            // A full page load resets the page's state: tell it again.
            Event::UserEvent(UserEvent::PageLoaded) => {
                if let Some(wv) = &webview {
                    set_background(wv, !focused);
                }
            }
            Event::UserEvent(UserEvent::Title(t)) => {
                // Spotify puts "Song • Artist" in the title: shows on taskbar hover.
                let t = t.trim();
                window.set_title(if t.is_empty() { "Shitify" } else { t });
            }
            Event::UserEvent(UserEvent::Media(action)) => {
                if let Some(wv) = &webview {
                    let _ = wv.evaluate_script(&format!(
                        "window.__shitifyControl && window.__shitifyControl({:?})",
                        action.js_name()
                    ));
                }
            }
            Event::UserEvent(UserEvent::Ipc(msg)) => {
                if debug && msg.starts_with("control:") {
                    use std::io::Write;
                    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("debug.log")) {
                        let _ = writeln!(f, "{msg}");
                    }
                }
                if let Some(page_ms) = msg.strip_prefix("ready:") {
                    let line = format!(
                        "content visible {} ms after launch (page clock {page_ms} ms)\n",
                        started.elapsed().as_millis()
                    );
                    let _ = fs::write(dir.join("timing.txt"), line);
                }
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // Drop the webview first so WebView2 shuts down cleanly and flushes cookies.
                webview.take();
                let _ = fs::remove_file(dir.join("window"));
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
