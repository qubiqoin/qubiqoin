// Derived from Genoryn Krypton (apps/krypton-wallet/src/main.rs: `mod window`); see NOTICE.

//! The wallet window: a native window with an embedded WebView2 view on
//! Windows, the system browser elsewhere (or when WebView2 is missing).
//!
//! The view may show the wallet's own page and nothing else. A navigation
//! to any other origin is refused; a link to one of QUBIQOIN's own sites is
//! handed to the system browser instead; nothing else is opened at all.

use crate::app::App;
use std::sync::Arc;

type Server = std::thread::JoinHandle<anyhow::Result<()>>;

/// Whether the view may navigate to `to`: the wallet's own origin only.
pub fn may_navigate(origin: &str, to: &str) -> bool {
    !origin.is_empty() && (to == origin || to.starts_with(&format!("{origin}/")))
}

#[cfg(windows)]
pub fn show(url: &str, app: Option<Arc<App>>, server: Option<Server>) {
    use crate::app::UiCmd;
    use tao::dpi::LogicalSize;
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoopBuilder};
    use tao::window::{Icon, WindowBuilder};

    #[derive(Debug)]
    enum User {
        Quit,
        ShowMain,
    }

    let event_loop = EventLoopBuilder::<User>::with_user_event().build();
    let icon = decode_icon().and_then(|(rgba, w, h)| Icon::from_rgba(rgba, w, h).ok());
    // Match both native surfaces to the first HTML frame.
    let background = if app
        .as_ref()
        .is_some_and(|a| a.settings.lock().light_theme == Some(true))
    {
        (248, 248, 250, 255)
    } else {
        (11, 11, 13, 255)
    };
    let Ok(window) = WindowBuilder::new()
        .with_title("QCoin Wallet")
        .with_inner_size(LogicalSize::new(1280.0, 860.0))
        .with_min_inner_size(LogicalSize::new(420.0, 600.0))
        .with_window_icon(icon)
        .with_background_color(background)
        .build(&event_loop)
    else {
        return fallback(url, server);
    };
    let origin = url
        .split('#')
        .next()
        .unwrap_or(url)
        .trim_end_matches('/')
        .to_string();
    let nav_origin = origin.clone();
    let built = wry::WebViewBuilder::new()
        .with_url(url)
        .with_background_color(background)
        .with_devtools(false)
        // The page reads the clipboard back after copying an address, to say
        // that it holds exactly that address.
        .with_clipboard(true)
        .with_navigation_handler(move |to| {
            if may_navigate(&nav_origin, &to) || to.starts_with("about:blank") {
                return true;
            }
            // One of QUBIQOIN's own sites goes to the system browser; any
            // other address goes nowhere.
            crate::server::open_browser(&to);
            false
        })
        .with_new_window_req_handler(|to, _| {
            crate::server::open_browser(&to);
            wry::NewWindowResponse::Deny
        })
        .build(&window);
    let Ok(webview) = built else {
        drop(window);
        return fallback(url, server);
    };
    // A wallet that was started by its own "switch network" button takes
    // the place of the window the click was made in: in front.
    if std::env::var_os(crate::RELAUNCHED_ENV).is_some() {
        window.set_focus();
    }
    // The server's way to this thread: a second start asks for the window.
    if let Some(a) = &app {
        let ask = parking_lot::Mutex::new(event_loop.create_proxy());
        *a.ui.lock() = Some(Box::new(move |c| match c {
            UiCmd::ShowMain => ask.lock().send_event(User::ShowMain).is_ok(),
        }));
    }
    // When the server stops (Quit), the window closes too.
    let proxy = event_loop.create_proxy();
    let watcher = server.map(|s| {
        std::thread::spawn(move || {
            let _ = s.join();
            let _ = proxy.send_event(User::Quit);
        })
    });
    let _keep = (webview, watcher);
    event_loop.run(move |event, _target, flow| {
        *flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => match &app {
                // While the miner runs the wallet keeps running without its
                // window (starting it again shows the window); otherwise
                // closing the window quits: the miner and the DNA are
                // stopped in order by the server.
                Some(a) => {
                    window.set_visible(false);
                    if !a.miner.is_running() {
                        a.quit.notify_one();
                    }
                }
                None => *flow = ControlFlow::Exit,
            },
            Event::UserEvent(User::ShowMain) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
            }
            Event::UserEvent(User::Quit) => *flow = ControlFlow::Exit,
            _ => {}
        }
    });
}

#[cfg(windows)]
fn decode_icon() -> Option<(Vec<u8>, u32, u32)> {
    let mut dec = png::Decoder::new(
        &include_bytes!("../../../design/assets/brand/png/qubiqoin-tile-dark-256.png")[..],
    );
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::ALPHA);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => buf
            .chunks(3)
            .flat_map(|c| [c[0], c[1], c[2], 255])
            .collect(),
        _ => return None,
    };
    Some((rgba, info.width, info.height))
}

#[cfg(not(windows))]
pub fn show(url: &str, _app: Option<Arc<App>>, server: Option<Server>) {
    fallback(url, server)
}

/// Without a native view the page opens in the system browser.
fn fallback(url: &str, server: Option<Server>) {
    #[cfg(windows)]
    let _ = crate::proc::hidden(
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]),
    )
    .spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    if let Some(s) = server {
        let _ = s.join();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_stays_on_the_wallets_own_origin() {
        let origin = "http://127.0.0.1:51234";
        assert!(may_navigate(origin, "http://127.0.0.1:51234"));
        assert!(may_navigate(origin, "http://127.0.0.1:51234/"));
        assert!(may_navigate(origin, "http://127.0.0.1:51234/ui/app.js"));
        for no in [
            "http://127.0.0.1:51235/",
            "http://127.0.0.1:512345/",
            "http://127.0.0.1:51234.evil.example/",
            "http://127.0.0.1:51234@evil.example/",
            "https://127.0.0.1:51234/",
            "https://qubiqoin.com/",
            "http://localhost:51234/",
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,<p>x",
            "",
        ] {
            assert!(!may_navigate(origin, no), "{no}");
        }
        assert!(!may_navigate("", "http://127.0.0.1:51234/"));
    }
}
