//! The PaperCow window on Windows: the same pages as in a browser tab, shown
//! in WebView2. The server keeps running inside this process; closing the
//! window quits. Links to other sites open in the user's own browser.

use anyhow::{Context, Result};
use std::path::Path;
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::run_return::EventLoopExtRunReturn,
    window::{Fullscreen, Icon, WindowBuilder},
};
use wry::{NewWindowResponse, WebContext, WebViewBuilder};

enum Ev { Title(String), Full(bool) }

/// Show `url` (an address on this computer's PaperCow server) until the window is closed.
pub fn show(url: &str, data_dir: &Path) -> Result<()> {
    let mut events = EventLoopBuilder::<Ev>::with_user_event().build();
    let icon = Icon::from_rgba(include_bytes!("../assets/icon-64.rgba").to_vec(), 64, 64).ok();
    let window = WindowBuilder::new()
        .with_title("PaperCow")
        .with_window_icon(icon)
        .with_inner_size(LogicalSize::new(1400.0, 900.0))
        .with_min_inner_size(LogicalSize::new(640.0, 420.0))
        .build(&events)?;

    // Keep the page's own storage with the library, not next to the program
    // (which may be in a folder the user cannot write to).
    let mut ctx = WebContext::new(Some(data_dir.join("webview")));
    let origin = url.find("/#").map_or(url, |i| &url[..=i]).to_string();
    let proxy = events.create_proxy();
    let full = events.create_proxy();
    let webview = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_url(url)
        .with_devtools(cfg!(debug_assertions))
        .with_navigation_handler(move |u| {
            if u.starts_with(&origin) || u == "about:blank" { return true }
            outside(&u);
            false
        })
        .with_new_window_req_handler(|u, _| { outside(&u); NewWindowResponse::Deny })
        // WebView2 can't fill the screen by itself, so reading mode asks the window to.
        .with_ipc_handler(move |r| match r.body().as_str() {
            "fullscreen" => { let _ = full.send_event(Ev::Full(true)); }
            "window" => { let _ = full.send_event(Ev::Full(false)); }
            _ => {}
        })
        .with_document_title_changed_handler(move |t| { let _ = proxy.send_event(Ev::Title(t)); })
        .build(&window)
        .context("The PaperCow window needs Microsoft Edge WebView2, which comes with Windows 11. \
                  Install it from https://go.microsoft.com/fwlink/p/?LinkId=2124703, or start PaperCow with --browser")?;

    events.run_return(|e, _, flow| {
        *flow = ControlFlow::Wait;
        match e {
            Event::UserEvent(Ev::Title(t)) => window.set_title(&t),
            Event::UserEvent(Ev::Full(on)) => window.set_fullscreen(on.then_some(Fullscreen::Borderless(None))),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
    drop(webview);
    Ok(())
}

/// Open a web link in the user's browser. Anything else (file:, other programs) is ignored.
fn outside(u: &str) {
    if u.starts_with("https://") || u.starts_with("http://") { let _ = open::that_detached(u); }
}

/// When started from a terminal, print there. A window program has no console of its own.
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS); }
}

/// Show a problem in a message box, since there may be no console to print it in.
pub fn alert(text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (t, c) = (wide(text), wide("PaperCow"));
    unsafe { MessageBoxW(std::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_OK | MB_ICONERROR); }
}
