//! The web view of the system, placed over the editor as a child of the main window: WebView2
//! on Windows, WKWebView on macOS, WebKitGTK on Linux (X11 only: a child window needs an X11
//! parent, and GTK runs alongside the loop of eframe). egui cannot draw it: it is a native
//! window of its own, on top of what egui paints, which the plugin moves, sizes and hides with
//! the pane it fills.

use super::Shared;
use eframe::egui;
use std::{cell::RefCell, rc::Rc};

/// Tells the IDE of a double Shift (two Shifts alone within 450 ms), which it reads itself
/// elsewhere.
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
const DOUBLE_SHIFT: &str = r#"(() => {
  let last = 0, alone = false;
  addEventListener('keydown', e => {
    alone = e.key === 'Shift' && !e.repeat && !e.ctrlKey && !e.altKey && !e.metaKey;
    if (e.key !== 'Shift') last = 0;
  }, true);
  addEventListener('keyup', e => {
    if (e.key !== 'Shift' || !alone) return;
    const now = Date.now();
    if (now - last < 450) { last = 0; window.ipc.postMessage('atelier:search'); } else last = now;
  }, true);
})();"#;

/// The browser engine: its profile (cookies, cache, storage) is the IDE's, in its data folder.
#[derive(Default)]
pub struct Engine {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    context: Option<wry::WebContext>,
    /// GTK was started, on the thread of the interface, for the first page.
    #[cfg(target_os = "linux")]
    gtk: bool,
}

/// One page: a web view of its own, with its history.
#[cfg_attr(
    not(any(windows, target_os = "macos", target_os = "linux")),
    allow(dead_code)
)]
pub struct View {
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    web: wry::WebView,
    /// Where it was last put, in pixels of the window, and whether it shows.
    #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
    placed: Option<[i32; 4]>,
}

impl Engine {
    /// A web view on `url`, hidden until it is placed. What it does (the address, the title,
    /// the pages it opens) goes to `shared`, and asks egui for a new frame.
    pub fn create(
        &mut self,
        url: &str,
        shared: Rc<RefCell<Shared>>,
        ctx: &egui::Context,
    ) -> Result<View, String> {
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        {
            let parent = crate::window::main_window().ok_or_else(|| tr!("web.unsupported"))?;
            #[cfg(target_os = "linux")]
            self.start_gtk(&parent)?;
            let context = self.context.get_or_insert_with(|| {
                wry::WebContext::new(Some(crate::cli::data_dir().join("web").join("profile")))
            });
            let loads = (shared.clone(), ctx.clone());
            let titles = (shared.clone(), ctx.clone());
            let windows = (shared.clone(), ctx.clone());
            let search = (shared, ctx.clone());
            let web = wry::WebViewBuilder::new_with_web_context(context)
                .with_url(url)
                .with_visible(false)
                .with_focused(false)
                .with_devtools(true)
                .with_on_page_load_handler(move |event, url| {
                    let mut shared = loads.0.borrow_mut();
                    shared.loading = matches!(event, wry::PageLoadEvent::Started);
                    if !shared.loading {
                        shared.loads += 1;
                    }
                    shared.url = url;
                    loads.1.request_repaint();
                })
                .with_document_title_changed_handler(move |title| {
                    titles.0.borrow_mut().title = title;
                    titles.1.request_repaint();
                })
                // A link to a new window opens in a new tab of the editor.
                .with_new_window_req_handler(move |url, _| {
                    windows.0.borrow_mut().new_windows.push(url);
                    windows.1.request_repaint();
                    wry::NewWindowResponse::Deny
                })
                // A double Shift in the page opens Search Everywhere, as in the rest of the IDE:
                // the page keeps the keys it is given.
                .with_initialization_script(DOUBLE_SHIFT)
                // Its console, and the answers of the scripts of the MCP tools.
                .with_initialization_script(super::remote::CONSOLE)
                .with_ipc_handler(move |request| {
                    let mut shared = search.0.borrow_mut();
                    match request.body().as_str() {
                        "atelier:search" => shared.search = true,
                        message => shared.messages.push(message.to_string()),
                    }
                    search.1.request_repaint();
                })
                .build_as_child(&parent)
                .map_err(|e| e.to_string())?;
            Ok(View { web, placed: None })
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        {
            let _ = (url, shared, ctx);
            Err(tr!("web.unsupported").into())
        }
    }
}

impl Engine {
    /// Lets GTK handle what happened to the pages (loads, titles, input) since the last frame,
    /// and asks for the next frame while `pages`: GTK only runs when egui draws. Nothing to do
    /// elsewhere, where the system runs the web views itself.
    pub fn pump(&mut self, ctx: &egui::Context, pages: bool) {
        #[cfg(target_os = "linux")]
        if self.gtk {
            // Bounded: a page that keeps GTK busy does not hold the interface.
            for _ in 0..64 {
                if !gtk::events_pending() {
                    break;
                }
                gtk::main_iteration_do(false);
            }
            if pages {
                ctx.request_repaint_after(std::time::Duration::from_millis(30));
            }
        }
        let _ = (ctx, pages);
    }

    /// Starts GTK on the thread of the interface, once: WebKitGTK lives in it. The main window
    /// must be an X11 one, a child window of which the web view is; under Wayland, says how to
    /// run the IDE with X11.
    #[cfg(target_os = "linux")]
    fn start_gtk(&mut self, parent: &crate::window::MainWindow) -> Result<(), String> {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let raw = parent.window_handle().map_err(|e| e.to_string())?.as_raw();
        if !matches!(raw, RawWindowHandle::Xlib(_)) {
            return Err(tr!("web.needs_x11").into());
        }
        if !self.gtk {
            // The X11 display of the window, even when a Wayland one is around too.
            gtk::gdk::set_allowed_backends("x11");
            gtk::init().map_err(|e| format!("{}: {e}", tr!("web.unsupported")))?;
            self.gtk = true;
        }
        Ok(())
    }
}

#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
impl View {
    /// Shows the page over `rect`, in pixels of the window.
    pub fn place(&mut self, rect: [i32; 4]) {
        if self.placed == Some(rect) {
            return;
        }
        let [x, y, w, h] = rect;
        let _ = self.web.set_bounds(wry::Rect {
            position: wry::dpi::PhysicalPosition::new(x, y).into(),
            size: wry::dpi::PhysicalSize::new(w.max(1) as u32, h.max(1) as u32).into(),
        });
        if self.placed.is_none() {
            let _ = self.web.set_visible(true);
        }
        self.placed = Some(rect);
    }
    pub fn hide(&mut self) {
        if self.placed.take().is_some() {
            let _ = self.web.set_visible(false);
        }
    }
    pub fn load(&self, url: &str) {
        let _ = self.web.load_url(url);
    }
    pub fn back(&self) {
        let _ = self.web.go_back();
    }
    pub fn forward(&self) {
        let _ = self.web.go_forward();
    }
    pub fn can_go_back(&self) -> bool {
        self.web.can_go_back().unwrap_or(false)
    }
    pub fn can_go_forward(&self) -> bool {
        self.web.can_go_forward().unwrap_or(false)
    }
    pub fn reload(&self) {
        let _ = self.web.reload();
    }
    pub fn devtools(&self) {
        if self.web.is_devtools_open() {
            self.web.close_devtools();
        } else {
            self.web.open_devtools();
        }
    }
    /// Gives the keyboard back to the window: the page keeps it once clicked, else.
    pub fn release_keyboard(&self) {
        let _ = self.web.focus_parent();
    }
    /// Runs a script in the page; what it has to say comes back through its IPC.
    pub fn run(&self, script: &str) -> Result<(), String> {
        self.web.evaluate_script(script).map_err(|e| e.to_string())
    }
    /// Where the page shows, in pixels of the window, if it does.
    pub fn placed(&self) -> Option<[i32; 4]> {
        self.placed
    }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
#[allow(dead_code)]
impl View {
    pub fn place(&mut self, _rect: [i32; 4]) {}
    pub fn hide(&mut self) {}
    pub fn load(&self, _url: &str) {}
    pub fn back(&self) {}
    pub fn forward(&self) {}
    pub fn can_go_back(&self) -> bool {
        false
    }
    pub fn can_go_forward(&self) -> bool {
        false
    }
    pub fn reload(&self) {}
    pub fn devtools(&self) {}
    pub fn release_keyboard(&self) {}
    pub fn run(&self, _script: &str) -> Result<(), String> {
        Err(tr!("web.unsupported").into())
    }
    pub fn placed(&self) -> Option<[i32; 4]> {
        None
    }
}
