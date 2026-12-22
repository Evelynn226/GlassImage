#![windows_subsystem = "windows"]
mod associations;
#[cfg(feature = "qa")]
mod capture;
mod glass;
#[cfg(not(feature = "qa"))]
mod instance;
mod library;
mod resources;
mod shell;
mod update;
use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{collections::HashMap, path::PathBuf};
use std::{env, fs, sync::mpsc, thread};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, WindowBuilder},
};
use tao::{
    event_loop::{EventLoopProxy, EventLoopWindowTarget},
    window::WindowId,
};
use wry::{DragDropEvent, NewWindowResponse, WebContext, WebViewBuilder, WebViewBuilderExtWindows};
enum Msg {
    Reveal,
    #[cfg(not(feature = "qa"))]
    Launch(Vec<std::path::PathBuf>),
    Call(Value),
    Send(Value),
}
fn s<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}
fn reply(v: &Value, r: Result<Value>) -> Value {
    match r {
        Ok(data) => json!({"id":v["id"],"data":data}),
        Err(e) => json!({"id":v["id"],"error":format!("{e:#}")}),
    }
}
fn main() {
    if let Err(e) = run() {
        rfd::MessageDialog::new()
            .set_title("GlassReader")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("{e:#}"))
            .show();
        std::process::exit(1)
    }
}
fn run() -> Result<()> {
    let arg = env::args_os().nth(1).unwrap_or_default();
    if arg == "--register" || arg == "--unregister" {
        return shell::set(arg == "--register");
    }
    #[cfg(not(feature = "qa"))]
    let dir = std::path::PathBuf::from(env::var_os("LOCALAPPDATA").context("找不到本地目录")?)
        .join("GlassReader");
    #[cfg(feature = "qa")]
    let report = env::current_dir()
        .context("测试目录")?
        .join(".work")
        .join("QA");
    #[cfg(feature = "qa")]
    let dir = if arg == "--session-write" || arg == "--session-read" {
        report.join("session-test")
    } else {
        report.join(format!("run-{}", std::process::id()))
    };

    fs::create_dir_all(&dir)?;
    #[cfg(not(feature = "qa"))]
    let files = env::args_os()
        .skip(1)
        .map(std::path::absolute)
        .collect::<std::io::Result<Vec<_>>>()?;
    #[cfg(not(feature = "qa"))]
    let Some(instance) = instance::Instance::acquire(&dir, &files)? else {
        return Ok(());
    };
    #[cfg(feature = "qa")]
    let files = Vec::<std::path::PathBuf>::new();
    #[cfg(feature = "qa")]
    let samples = library::samples(&dir)?;
    #[cfg(not(feature = "qa"))]
    let samples = Vec::<std::path::PathBuf>::new();
    let shelf = library::load_shelf(&dir);
    let initial = json!({
        "version":update::VERSION,"prefs":library::read(&dir.join("preferences.json")),
        "shelf":shelf,"session":library::read(&dir.join("session.json")),
        "samples":samples,"files":files,"shell":shell::active()
    });
    #[cfg(feature = "qa")]
    {
        fs::write(
            dir.join("测试资料/测试 图.png"),
            include_bytes!("../assets/app.png"),
        )?;
        fs::write(dir.join("other.png"), include_bytes!("../assets/md.png"))?;
    }
    let events = EventLoopBuilder::<Envelope>::with_user_event().build();
    let proxy = events.create_proxy();
    // One ordered writer across windows. Rendering and document workers stay window-local.
    let (state_tx, state_rx) = mpsc::channel::<Envelope>();
    let storage = proxy.clone();
    let profile = dir.clone();
    thread::spawn(move || {
        let mut state = library::Library::default();
        for (id, msg) in state_rx {
            if let Msg::Call(v) = msg {
                let result = state.work(&profile, &v);
                let _ = storage.send_event((id, Msg::Send(reply(&v, result))));
            }
        }
    });
    let runtime = Runtime {
        dir,
        proxy,
        #[cfg(feature = "qa")]
        report,
        #[cfg(feature = "qa")]
        restore: arg == "--session-read",
    };
    let (mut active, first) = runtime.create(&events, initial)?;
    let mut windows = HashMap::from([(active, first)]);
    let mut pending = HashMap::<WindowId, (WindowId, Value)>::new();
    let mut sessions = std::collections::BTreeMap::new();
    #[cfg(not(feature = "qa"))]
    let mut launch = Some((instance, active));
    events.run(move |event, target, flow| {
        *flow = ControlFlow::Wait;
        let (id, event) = match event {
            Event::UserEvent((from, msg)) => {
                #[cfg(not(feature = "qa"))]
                if let Msg::Launch(_) = msg {
                    return windows.get_mut(&active).unwrap()(Event::UserEvent(msg), flow);
                }
                (from, Event::UserEvent(msg))
            }
            Event::WindowEvent {
                window_id,
                event: ref ev,
                ..
            } => {
                if matches!(ev, WindowEvent::Focused(true)) && windows.contains_key(&window_id) {
                    active = window_id;
                }
                (
                    window_id,
                    event.map_nonuser_event().unwrap_or_else(|_| unreachable!()),
                )
            }
            _ => return,
        };
        if !windows.contains_key(&id) {
            return;
        }
        if let Event::UserEvent(Msg::Call(mut v)) = event {
            match s(&v, "op") {
                #[cfg(not(feature = "qa"))]
                "painted" if launch.is_some() => {
                    let (primary, initial_id) = launch.take().unwrap();
                    let proxy = runtime.proxy.clone();
                    thread::spawn(move || {
                        primary.listen(|paths| {
                            proxy.send_event((initial_id, Msg::Launch(paths))).is_ok()
                        })
                    });
                }
                "focused" => {
                    active = id;
                    return;
                }
                "detach" => {
                    let data = json!({
                        "version":update::VERSION,"prefs":v["prefs"].take(),
                        "shelf":library::load_shelf(&runtime.dir),"transfer":v["tab"].take(),
                        "samples":[],"shell":shell::active()
                    });
                    match runtime.create(target, data) {
                        Ok((child, window)) => {
                            windows.insert(child, window);
                            pending.insert(child, (id, json!({"id":v["id"]})));
                            let proxy = runtime.proxy.clone();
                            thread::spawn(move || {
                                thread::sleep(std::time::Duration::from_secs(25));
                                let _ =
                                    proxy.send_event((child, Msg::Call(json!({"op":"timeout"}))));
                            });
                        }
                        Err(err) => {
                            let _ = runtime
                                .proxy
                                .send_event((id, Msg::Send(reply(&v, Err(err)))));
                        }
                    }
                    return;
                }
                "accepted" | "timeout" => {
                    if let Some((parent, req)) = pending.remove(&id) {
                        let result = if v["ok"] == true {
                            Ok(Value::Bool(true))
                        } else {
                            let _ = runtime
                                .proxy
                                .send_event((id, Msg::Call(json!({"op":"quit"}))));
                            Err(anyhow::anyhow!(
                                "无法分离标签，原标签已保留。{}",
                                s(&v, "error")
                            ))
                        };
                        let _ = runtime
                            .proxy
                            .send_event((parent, Msg::Send(reply(&req, result))));
                    }
                    return;
                }
                "session" | "preferences" | "shelf" => {
                    if v["op"] == "shelf" {
                        for &other in windows.keys().filter(|&&w| w != id) {
                            let _ = runtime.proxy.send_event((
                                other,
                                Msg::Send(
                                    json!({"event":"shelf","path":v["path"],"data":v["data"]}),
                                ),
                            ));
                        }
                    }
                    if v["op"] == "session" {
                        sessions.insert(id, v["data"].take());
                        v["data"] = merged_session(sessions.values(), &sessions[&id]);
                    }
                    let _ = state_tx.send((id, Msg::Call(v)));
                    return;
                }
                _ => {}
            }
            windows.get_mut(&id).unwrap()(Event::UserEvent(Msg::Call(v)), flow);
            if *flow == ControlFlow::Exit {
                windows.remove(&id);
                sessions.remove(&id);
                if let Some((parent, req)) = pending.remove(&id) {
                    let _ = runtime.proxy.send_event((
                        parent,
                        Msg::Send(reply(&req, Err(anyhow::anyhow!("新窗口已关闭")))),
                    ));
                }
                if !windows.is_empty() {
                    *flow = ControlFlow::Wait;
                    if active == id {
                        active = *windows.keys().next().unwrap();
                    }
                }
            }
        } else {
            windows.get_mut(&id).unwrap()(event, flow);
        }
    })
}

// A restored session opens as a single strip, keeping each window's tab order.
fn merged_session<'a>(sessions: impl Iterator<Item = &'a Value>, current: &Value) -> Value {
    let mut seen = std::collections::HashSet::new();
    let paths: Vec<_> = sessions
        .flat_map(|s| s["paths"].as_array().into_iter().flatten())
        .filter(|path| seen.insert(path.as_str().unwrap_or_default().to_lowercase()))
        .collect();
    json!({"paths":paths,"active":current["active"]})
}

type Envelope = (WindowId, Msg);
type Handler = Box<dyn FnMut(Event<'_, Msg>, &mut ControlFlow)>;
#[derive(Clone)]
struct Sender(WindowId, EventLoopProxy<Envelope>);
impl Sender {
    fn send_event(&self, msg: Msg) -> Result<(), ()> {
        self.1.send_event((self.0, msg)).map_err(|_| ())
    }
}
struct Runtime {
    dir: PathBuf,
    proxy: EventLoopProxy<Envelope>,
    #[cfg(feature = "qa")]
    report: PathBuf,
    #[cfg(feature = "qa")]
    restore: bool,
}
impl Runtime {
    fn create(
        &self,
        events: &EventLoopWindowTarget<Envelope>,
        mut initial: Value,
    ) -> Result<(WindowId, Handler)> {
        let dir = &self.dir;
        let detached = initial["transfer"].is_object();
        #[cfg(feature = "qa")]
        let report = self.report.clone();
        #[cfg(feature = "qa")]
        let restore = self.restore;
        let win = WindowBuilder::new()
            .with_visible(false)
            .with_title("GlassReader")
            .with_decorations(false)
            .with_transparent(true)
            .with_no_redirection_bitmap(true)
            .with_drag_and_drop(true)
            .with_window_icon(Icon::from_resource(1, None).ok())
            .with_inner_size(LogicalSize::new(1160., 764.))
            .with_min_inner_size(LogicalSize::new(780., 540.))
            .build(events)?;
        if let Some(m) = win.current_monitor() {
            let sz = m.size();
            let pos = m.position();
            let sc = m.scale_factor();
            let w = (sz.width as f64 / sc - 36.).clamp(780., 1160.);
            let h = (sz.height as f64 / sc - 94.).clamp(540., 764.);
            win.set_inner_size(LogicalSize::new(w, h));
            win.set_outer_position(tao::dpi::PhysicalPosition::new(
                pos.x + (sz.width as i32 - (w * sc) as i32) / 2,
                pos.y + ((sz.height as i32 - (h * sc) as i32) / 2 - 18).max(0),
            ));
        }
        if detached {
            // Place the new window near the drop, constrained to the destination monitor.
            let mut pt = windows_sys::Win32::Foundation::POINT::default();
            if unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt) } != 0 {
                use windows_sys::Win32::Graphics::Gdi::{
                    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
                };
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                if unsafe {
                    GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info)
                } != 0
                {
                    let work = info.rcWork;
                    let outer = win.outer_size();
                    win.set_outer_position(tao::dpi::PhysicalPosition::new(
                        (pt.x - 180)
                            .clamp(work.left, (work.right - outer.width as i32).max(work.left)),
                        (pt.y - 64)
                            .clamp(work.top, (work.bottom - outer.height as i32).max(work.top)),
                    ));
                }
            }
        }
        let id = win.id();
        let sender = Sender(id, self.proxy.clone());
        let hwnd = win.hwnd();
        // Warm up the renderer concurrently with WebView2 creation.
        let mut cloaked = initial["prefs"]["glass"] != false && glass::opening(hwnd, true);
        if cloaked {
            win.set_visible(true);
        }
        glass::look(hwnd, &initial["prefs"]);
        let ipc = sender.clone();
        let dropper = ipc.clone();
        let mut ctx = WebContext::new(Some(dir.join("WebView2")));
        let html = include_str!("../ui/index.html")
            .replace("/*css*/", include_str!("../ui/style.css"))
            .replace(
                "LAKE_IMAGE",
                &STANDARD.encode(include_bytes!("../assets/lake.jpg")),
            )
            .replace("<!--logo-->", include_str!("../assets/app.svg"))
            .replace("<!--md-->", include_str!("../assets/md.svg"))
            .replace("/*icons*/", include_str!("../ui/icons.js"))
            .replace(
                "/*vendor*/",
                concat!(
                    include_str!("../ui/marked.js"),
                    "\n",
                    include_str!("../ui/purify.js"),
                    "\n"
                ),
            )
            .replace(
                "/*app*/",
                concat!(
                    include_str!("../ui/app.js"),
                    "\n",
                    include_str!("../ui/study.js"),
                    "\n",
                    include_str!("../ui/tabs.js"),
                    "\n",
                    include_str!("../ui/marks.js"),
                    "\ninit();"
                ),
            );
        let first = std::cell::Cell::new(true);
        let resources = resources::Resources::default();
        let web = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_transparent(true)
            .with_navigation_handler(move |url| {
                url == "about:blank" || (url.starts_with("data:text/html") && first.replace(false))
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_asynchronous_custom_protocol("grasset".into(), resources.handler())
            .with_html(html)
            .with_hotkeys_zoom(false)
            .with_browser_accelerator_keys(false)
            .with_general_autofill_enabled(false)
            .with_drag_drop_handler(move |e| {
                let v = match e {
                    DragDropEvent::Enter { .. } => json!({"event":"drag"}),
                    DragDropEvent::Leave => json!({"event":"leave"}),
                    DragDropEvent::Drop { paths, .. } => json!({"event":"drop","paths":paths}),
                    _ => return true,
                };
                let _ = dropper.send_event(Msg::Send(v));
                true
            })
            .with_ipc_handler(move |r| {
                if let Ok(v) = serde_json::from_str(r.body()) {
                    let _ = ipc.send_event(Msg::Call(v));
                }
            })
            .build(&win)?;
        // Keep large shelf cover decodes off the document and annotation queue.
        let (cover_tx, cover_rx) = mpsc::channel::<Value>();
        let cover_proxy = sender.clone();
        thread::spawn(move || {
            let _apt = paper::Apartment::enter();
            for v in cover_rx {
                let result = library::cover(std::path::Path::new(s(&v, "path")));
                if cover_proxy
                    .send_event(Msg::Send(reply(&v, result)))
                    .is_err()
                {
                    break;
                }
            }
        });
        let (ocr_tx, ocr_rx) = mpsc::channel::<Value>();
        let recognition = resources.clone();
        let ocr_proxy = sender.clone();
        thread::spawn(move || {
            let _apt = paper::Apartment::enter();
            for v in ocr_rx {
                let result = recognition.words(
                    v["token"].as_u64().unwrap_or(0),
                    v["index"].as_u64().unwrap_or(0) as u32,
                    v["lang"] == "en",
                );
                if ocr_proxy.send_event(Msg::Send(reply(&v, result))).is_err() {
                    break;
                }
            }
        });
        let (tx, rx) = mpsc::channel::<Value>();
        let proxy = sender.clone();
        let folder = dir.clone();
        thread::spawn(move || {
            let _apt = paper::Apartment::enter();
            let mut lib = library::Library::new(resources);
            for v in rx {
                let result = lib.work(&folder, &v);
                if proxy.send_event(Msg::Send(reply(&v, result))).is_err() {
                    break;
                }
            }
        });
        let background = sender;
        let mut minimized = false;
        let mut closing = false;
        Ok((
            id,
            Box::new(move |event, flow| {
                *flow = ControlFlow::Wait;
                let _keep = &ctx;
                let send = |v: Value| {
                    let _ = web.evaluate_script(&format!("window.receive?.({v})"));
                };
                let mut v = match event {
                    #[cfg(not(feature = "qa"))]
                    Event::UserEvent(Msg::Launch(paths)) => {
                        if !closing {
                            win.set_minimized(false);
                            win.set_focus();
                            rf_glass::shown(hwnd);
                            send(json!({"event":"launch","paths":paths}));
                        }
                        return;
                    }
                    Event::UserEvent(Msg::Reveal) => {
                        if cloaked {
                            glass::opening(hwnd, false);
                            cloaked = false;
                            if !closing {
                                win.set_focus();
                                rf_glass::shown(hwnd);
                            }
                        }
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::CursorEntered { .. },
                        ..
                    } => {
                        rf_glass::pointer_over(hwnd);
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::Focused(true),
                        ..
                    } => {
                        if !closing {
                            rf_glass::shown(hwnd);
                        }
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::Resized(size),
                        ..
                    } => {
                        let now = size.width == 0 || size.height == 0 || win.is_minimized();
                        if minimized && !now && !closing {
                            rf_glass::shown(hwnd);
                        }
                        minimized = now;
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::CloseRequested,
                        ..
                    } => {
                        send(json!({"event":"close"}));
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::DroppedFile(path),
                        ..
                    } => {
                        send(json!({"event":"drop","paths":[path]}));
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::HoveredFile(_),
                        ..
                    } => {
                        send(json!({"event":"drag"}));
                        return;
                    }
                    Event::WindowEvent {
                        event: WindowEvent::HoveredFileCancelled,
                        ..
                    } => {
                        send(json!({"event":"leave"}));
                        return;
                    }
                    Event::UserEvent(Msg::Send(r)) => {
                        send(r);
                        return;
                    }
                    Event::UserEvent(Msg::Call(v)) => v,
                    _ => return,
                };
                let data = match s(&v, "op") {
                    "browse" => {
                        send(reply(
                            &v,
                            update::browse(v["releases"] == true).map(|_| Value::Null),
                        ));
                        return;
                    }
                    "updates" => {
                        let proxy = background.clone();
                        thread::spawn(move || {
                            let _ = proxy.send_event(Msg::Send(reply(&v, update::check())));
                        });
                        return;
                    }
                    "cover" => {
                        let _ = cover_tx.send(v);
                        return;
                    }
                    "words" => {
                        let _ = ocr_tx.send(v);
                        return;
                    }
                    "init" => {
                        win.set_visible(true);
                        rf_glass::shown(hwnd);
                        #[cfg(feature = "qa")]
                        if detached {
                            let _ = web.evaluate_script(include_str!("../tools/detach-qa.js"));
                        } else {
                            let _ = web.evaluate_script(if restore {
                                include_str!("../tools/restore-qa.js")
                            } else {
                                include_str!("../tools/qa.js")
                            });
                        }
                        initial.take()
                    }
                    "painted" => {
                        if cloaked {
                            let proxy = background.clone();
                            thread::spawn(move || {
                                // Bounded wait even if desktop capture is unavailable.
                                let start = std::time::Instant::now();
                                while start.elapsed().as_millis() < 180
                                    && rf_glass::present_seq(hwnd) == 0
                                    && matches!(
                                        rf_glass::state(hwnd),
                                        rf_glass::GlassState::Starting
                                            | rf_glass::GlassState::Running
                                    )
                                {
                                    thread::sleep(std::time::Duration::from_millis(5));
                                }
                                #[cfg(feature = "qa")]
                                let _ = proxy.send_event(Msg::Send(json!({
                                    "event":"firstPaint", "frames":rf_glass::present_seq(hwnd),
                                    "elapsed":start.elapsed().as_millis()
                                })));
                                let _ = proxy.send_event(Msg::Reveal);
                            });
                        }
                        return;
                    }
                    "min" => {
                        win.set_minimized(true);
                        return;
                    }
                    "max" => {
                        win.set_maximized(!win.is_maximized());
                        return;
                    }
                    "drag" => {
                        let _ = win.drag_window();
                        return;
                    }
                    "resize" => {
                        use ResizeDirection::*;
                        let d = match s(&v, "dir") {
                            "n" => North,
                            "s" => South,
                            "e" => East,
                            "w" => West,
                            "ne" => NorthEast,
                            "nw" => NorthWest,
                            "sw" => SouthWest,
                            _ => SouthEast,
                        };
                        if !win.is_maximized() {
                            let _ = win.drag_resize_window(d);
                        }
                        return;
                    }
                    "defaults" => {
                        send(reply(&v, associations::choose().map(|_| Value::Null)));
                        return;
                    }
                    "hide" => {
                        closing = true;
                        #[cfg(feature = "qa")]
                        let hide_time = std::time::Instant::now();
                        win.set_visible(false);
                        #[cfg(feature = "qa")]
                        {
                            let visible = unsafe {
                                windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(
                                    hwnd as _,
                                )
                            } != 0;
                            let data = json!({"visible":visible,"hideMicros":hide_time.elapsed().as_micros()});
                            let _ = fs::write(report.join("close.json"), data.to_string());
                        }
                        rf_glass::detach(hwnd);
                        return;
                    }
                    "restore" => {
                        closing = false;
                        win.set_visible(true);
                        glass::look(hwnd, &v);
                        return;
                    }
                    "quit" => {
                        if !closing {
                            win.set_visible(false);
                            rf_glass::detach(hwnd);
                        }
                        *flow = ControlFlow::Exit;
                        return;
                    }
                    "look" => {
                        glass::look(hwnd, &v);
                        glass::status(hwnd)
                    }
                    "status" => {
                        let mut st = glass::status(hwnd);
                        st["visible"] = json!(win.is_visible());
                        st["min"] = json!(win.is_minimized());
                        st["focus"] = json!(win.is_focused());
                        st
                    }
                    "fonts" => json!(glass::fonts()),
                    "shell" => {
                        send(reply(
                            &v,
                            shell::set(v["on"] == true).map(|_| json!(shell::active())),
                        ));
                        return;
                    }
                    "pick" => json!(
                        rfd::FileDialog::new()
                            .set_parent(&win)
                            .add_filter("阅读文件", &["pdf", "epub", "md", "markdown"])
                            .pick_files()
                    ),
                    "save" => {
                        if v["as"] == true {
                            let Some(dest) = rfd::FileDialog::new()
                                .set_parent(&win)
                                .set_file_name(s(&v, "name"))
                                .add_filter("Markdown", &["md", "markdown"])
                                .save_file()
                            else {
                                send(reply(&v, Ok(Value::Null)));
                                return;
                            };
                            if v["reserved"].as_array().is_some_and(|paths| {
                                paths.iter().any(|item| {
                                    item.as_str().is_some_and(|p| {
                                        p.to_lowercase() == dest.to_string_lossy().to_lowercase()
                                    })
                                })
                            }) {
                                send(reply(
                                    &v,
                                    Err(anyhow::anyhow!("目标文件已在另一个标签中打开")),
                                ));
                                return;
                            }
                            v["path"] = json!(dest)
                        } else {
                            v["path"] = Value::Null
                        }
                        let _ = tx.send(v);
                        return;
                    }
                    "title" => {
                        win.set_title(s(&v, "text"));
                        return;
                    }
                    #[cfg(feature = "qa")]
                    "shot" => {
                        let _ = capture::snapshot(&web, &report, s(&v, "name"));
                        return;
                    }
                    #[cfg(feature = "qa")]
                    "report" => {
                        let _ = fs::write(
                            report.join(if detached { "detached.json" } else { "qa.json" }),
                            v["data"].to_string(),
                        );
                        return;
                    }
                    _ => {
                        let _ = tx.send(v);
                        return;
                    }
                };
                send(reply(&v, Ok(data)))
            }),
        ))
    }
}

#[test]
fn combined_session_keeps_tab_order_without_duplicate_paths() {
    let a = json!({"paths":["A.md","B.epub"],"active":"B.epub"});
    let b = json!({"paths":["C.pdf","a.md"],"active":"C.pdf"});
    assert_eq!(
        merged_session([&a, &b].into_iter(), &b),
        json!({"paths":["A.md","B.epub","C.pdf"],"active":"C.pdf"})
    );
}
