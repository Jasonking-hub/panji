#![windows_subsystem = "windows"]

mod clean;
mod recycle;
mod scan;
mod update;
mod view;

use scan::{Index, Matches};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    env, fs, io,
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Instant,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    platform::windows::IconExtWindows,
    window::{Icon, Theme, WindowBuilder},
};
use view::{Query, Sizes};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use wry::{DragDropEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows};

#[derive(Clone, Copy, Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    fn native(self) -> Option<Theme> {
        match self {
            Self::System => None,
            Self::Light => Some(Theme::Light),
            Self::Dark => Some(Theme::Dark),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "lowercase")]
enum Action {
    Ready,
    Theme { theme: Appearance },
    Updates,
    Install,
    Pick,
    Scan { path: PathBuf },
    Check { min: u64 },
    Page(Query),
    Reveal { id: usize },
    Folder { id: usize },
    Preview { picks: Vec<clean::Pick> },
    Commit,
    Discard,
    Undo,
    Bin,
    Cancel,
    Clear,
}

enum Msg {
    Input(Action),
    Latest(Result<Option<update::Release>, String>),
    Installed(Result<(), String>),
    Progress(Value),
    Scanned(io::Result<Index>),
    Checked(io::Result<Matches>),
    Refused(String),
    Moved(Result<Sender<()>, String>),
    Restored(Result<(), String>),
}

fn move_batch(index: Arc<Index>, plan: clean::Plan, proxy: EventLoopProxy<Msg>) {
    thread::spawn(move || {
        if let Err(e) = plan.verify(&index) {
            let _ = proxy.send_event(Msg::Refused(e.to_string()));
            return;
        }
        let batch = match recycle::send(plan.targets.iter().map(|&i| index.rows[i].path.as_path()))
        {
            Ok(batch) => batch,
            Err(e) => {
                let _ = proxy.send_event(Msg::Moved(Err(e.to_string())));
                return;
            }
        };
        drop(index);
        // Keep shell objects on their original STA. Closing the window or replacing
        // the last successful batch drops the sender and releases these references.
        let (tx, rx) = mpsc::channel();
        if proxy.send_event(Msg::Moved(Ok(tx))).is_ok() && rx.recv().is_ok() {
            let _ = proxy.send_event(Msg::Restored(batch.restore().map_err(|e| e.to_string())));
        }
    });
}

fn disk(path: &Path) -> Value {
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // NUL-terminated path; both output pointers refer to live u64 values.
    unsafe {
        GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, std::ptr::null_mut());
    }
    json!({"free":free, "total":total})
}

fn worker(task: Action, proxy: EventLoopProxy<Msg>, index: Arc<Index>, cancel: Arc<AtomicBool>) {
    thread::spawn(move || {
        let mut last = Instant::now();
        let progress = |n: u64, bytes: u64, path: &Path| {
            if cancel.load(Ordering::Relaxed) {
                return false;
            }
            if last.elapsed().as_millis() >= 95 {
                last = Instant::now();
                let _ = proxy.send_event(Msg::Progress(json!({
                    "n":n, "bytes":bytes, "path":path.to_string_lossy()
                })));
            }
            true
        };
        let msg = match task {
            Action::Scan { path } => Msg::Scanned(Index::scan(path, progress)),
            Action::Check { min } => Msg::Checked(index.duplicates(min, progress)),
            _ => unreachable!(),
        };
        let _ = proxy.send_event(msg);
    });
}

fn main() {
    if let Err(err) = launch() {
        rfd::MessageDialog::new()
            .set_title("盘迹无法启动")
            .set_description(format!("请检查 Windows WebView2 运行时。\n{err}"))
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn launch() -> Result<(), Box<dyn std::error::Error>> {
    let data =
        PathBuf::from(env::var_os("LOCALAPPDATA").ok_or("找不到应用数据目录")?).join("Panji");
    fs::create_dir_all(&data)?;
    let preference = data.join("theme.json");
    let theme: Appearance = fs::read(&preference)
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default();
    let history = data.join("recent.json");
    let mut recent: Vec<PathBuf> = fs::read(&history)
        .ok()
        .and_then(|s| serde_json::from_slice(&s).ok())
        .unwrap_or_default();
    let mut argument = env::args_os().nth(1).map(PathBuf::from);
    let events = EventLoopBuilder::<Msg>::with_user_event().build();
    let ui = events.create_proxy();
    let ipc = ui.clone();
    let drag = ui.clone();
    let window = WindowBuilder::new()
        .with_title("盘迹  ·  工程空间分析")
        .with_theme(theme.native())
        .with_inner_size(LogicalSize::new(1140., 760.))
        .with_min_inner_size(LogicalSize::new(815., 540.))
        .with_window_icon(Icon::from_resource(1, None).ok())
        .build(&events)?;
    let html = include_str!("index.html")
        .replace(
            "data-preference=\"system\"",
            &format!("data-preference={}", json!(theme)),
        )
        .replace("{{version}}", env!("CARGO_PKG_VERSION"))
        .replace("/*style*/", include_str!("style.css"))
        .replace("/*app*/", include_str!("app.js"));
    let mut context = WebContext::new(Some(data.join("WebView")));
    let initial = std::cell::Cell::new(true);
    let web = WebViewBuilder::new_with_web_context(&mut context)
        .with_theme(wry::Theme::Auto)
        .with_background_color(if window.theme() == Theme::Dark {
            (18, 23, 31, 255)
        } else {
            (255, 255, 255, 255)
        })
        .with_html(html)
        .with_navigation_handler(move |url| {
            (url == "about:blank" || url.starts_with("data:text/html")) && initial.replace(false)
        })
        .with_ipc_handler(move |msg| {
            if let Ok(action) = serde_json::from_str(msg.body()) {
                let _ = ipc.send_event(Msg::Input(action));
            }
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event
                && let Some(path) = paths.into_iter().next()
            {
                let _ = drag.send_event(Msg::Input(Action::Scan { path }));
            }
            true
        })
        .build(&window)?;
    let mut index = Arc::new(Index::default());
    let mut previous = Sizes::new();
    let mut current_dir = 0;
    let mut duplicates = None;
    let mut busy = false;
    let mut pending = None;
    let mut undo: Option<Sender<()>> = None;
    let mut moving = false;
    let mut updating = false;
    let mut checking_update = false;
    let mut available: Option<update::Release> = None;
    let cancel = Arc::new(AtomicBool::new(false));
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let msg = match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                if moving || updating {return;}
                cancel.store(true, Ordering::Relaxed);
                *flow = ControlFlow::Exit;
                return;
            }
            Event::UserEvent(msg) => msg,
            _ => return,
        };
        let send = |kind: &str, data: Value| {
            let _ = web.evaluate_script(&format!("receive('{kind}',{data})"));
        };
        let open = |path| {
            let _ = ui.send_event(Msg::Input(Action::Scan { path }));
        };
        match msg {
            Msg::Input(Action::Theme { theme }) => {
                window.set_theme(theme.native());
                if fs::write(&preference, json!(theme).to_string()).is_err() {
                    send("preferenceError",json!("外观已切换，但无法保存到本机。"));
                }
            }
            Msg::Input(Action::Updates) => {
                if checking_update || updating {return;}
                checking_update=true;
                send("update",json!({"state":"checking"}));
                let proxy=ui.clone();
                thread::spawn(move || {
                    let _=proxy.send_event(Msg::Latest(update::check()));
                });
            }
            Msg::Latest(result) => {
                checking_update=false;
                match result {
                    Ok(release) => {
                        available=release;
                        send("update",available.as_ref().map_or_else(
                            || json!({"state":"current"}), |r| r.notice(None)));
                    }
                    Err(e) => {
                        available=None;
                        send("update",json!({"state":"error","error":e}));
                    }
                }
            }
            Msg::Input(Action::Install) => {
                let Some(release)=available.clone() else {return;};
                if checking_update || updating {return;}
                if busy || pending.is_some() {
                    send("update",release.notice(Some("请先完成当前任务，再更新。")));
                    return;
                }
                updating=true;
                send("update",json!({"state":"installing"}));
                let proxy=ui.clone();
                thread::spawn(move || {
                    let _=proxy.send_event(Msg::Installed(release.install()));
                });
            }
            Msg::Installed(Ok(())) => *flow=ControlFlow::Exit,
            Msg::Installed(Err(e)) => {
                updating=false;
                if let Some(r)=&available {send("update",r.notice(Some(&e)));}
            }
            Msg::Input(_) if updating => (),
            Msg::Input(Action::Cancel) => cancel.store(true, Ordering::Relaxed),
            Msg::Input(Action::Ready) => {
                send("recent", json!(recent));
                if let Some(path) = argument.take() {
                    open(path);
                } else if let Some(root) = index.rows.first() {
                    send(
                        "scanned",
                        json!({"stats":index.summary(&previous),"disk":disk(&root.path)}),
                    );
                }
            }
            Msg::Input(_) if busy => (),
            Msg::Input(task @ (Action::Preview{..} | Action::Folder{..}))=>{
                pending=None;
                let plan=match task {
                    Action::Preview{picks}=>index.plan(&picks,duplicates.as_ref()),
                    Action::Folder{id}=>index.folder_plan(id,duplicates.as_ref()),
                    _=>unreachable!(),
                };
                match plan {
                    Ok(plan)=>{
                        send("preview",plan.preview(&index));
                        pending=Some(plan);
                    }
                    Err(e)=>send("error",json!(e.to_string())),
                }
            }
            Msg::Input(Action::Discard)=>pending=None,
            Msg::Input(Action::Commit)=>{
                let Some(plan)=pending.take() else {
                    send("error",json!("请再次核对待清理清单。"));
                    return;
                };
                busy=true;
                moving=true;
                send("busy",json!({"job":"正在核对并移入回收站"}));
                move_batch(index.clone(),plan,ui.clone());
            }
            Msg::Input(Action::Undo)=>{
                pending=None;
                if let Some(tx)=undo.take() && tx.send(()).is_ok(){
                    busy=true;
                    moving=true;
                    send("busy",json!({"job":"正在还原原始文件和目录"}));
                } else { send("error",json!("当前没有可撤销的批次。请打开回收站查看。")); }
            }
            Msg::Input(Action::Bin)=>{
                if let Err(e)=Command::new("explorer.exe").arg("shell:RecycleBinFolder").spawn(){
                    send("error",json!(e.to_string()));
                }
            }
            Msg::Input(Action::Clear) => {
                recent.clear();
                if let Err(e) = fs::remove_file(&history)
                    && e.kind() != io::ErrorKind::NotFound
                {
                    send("error", json!(e.to_string()));
                }
                send("recent", json!(recent));
            }
            Msg::Input(Action::Pick) => {
                if let Some(folder) = rfd::FileDialog::new()
                    .set_parent(&window)
                    .set_title("选择要分析的文件夹")
                    .pick_folder()
                {
                    open(folder);
                }
            }
            Msg::Input(task @ (Action::Scan { .. } | Action::Check { .. })) => {
                pending=None;
                let task = match task {
                    Action::Scan { path } => {
                        let Ok(path) = std::path::absolute(path) else {
                            send("error", json!("无法识别该路径"));
                            return;
                        };
                        send("busy", json!({"path":path.to_string_lossy()}));
                        Action::Scan { path }
                    }
                    Action::Check { .. } => {
                        send("busy", json!({"check":true}));
                        task
                    }
                    _ => unreachable!(),
                };
                cancel.store(false, Ordering::Relaxed);
                busy = true;
                worker(task, ui.clone(), index.clone(), cancel.clone());
            }
            Msg::Input(Action::Page(query)) => {
                current_dir = query.id;
                send("page", json!({"serial":query.serial, "page":index.page(&query, &previous, duplicates.as_ref())}));
            }
            Msg::Input(Action::Reveal { id }) => {
                if let Some(r) = index.rows.get(id) {
                    if !r.path.exists() {
                        send("error", json!("文件已移动或无法访问，请刷新扫描。"));
                    } else {
                        let mut cmd = Command::new("explorer.exe");
                        if id != 0 {
                            cmd.arg("/select,");
                        }
                        if let Err(e) = cmd.arg(&r.path).spawn() {
                            send("error", json!(e.to_string()));
                        }
                    }
                }
            }
            Msg::Progress(data) => send("progress", data),
            Msg::Refused(reason)=>{
                moving=false;
                busy=false;
                send("error",json!(reason));
            }
            Msg::Moved(result)=>{
                moving=false;
                busy=false;
                let error=match result {
                    Ok(tx)=>{undo=Some(tx);None}
                    Err(e)=>Some(e),
                };
                send("completed",json!({"error":error,"undo":undo.is_some()}));
                open(index.rows[0].path.clone());
            }
            Msg::Restored(result)=>{
                moving=false;
                busy=false;
                send("completed",json!({"error":result.err(),"restored":true,"undo":false}));
                open(index.rows[0].path.clone());
            }
            Msg::Scanned(_) | Msg::Checked(_) if cancel.load(Ordering::Relaxed) => {
                busy = false;
                send("cancelled", Value::Null);
            }
            Msg::Scanned(Err(e)) | Msg::Checked(Err(e)) => {
                busy = false;
                send("error", json!(e.to_string()));
            }
            Msg::Scanned(Ok(next)) => {
                busy = false;
                previous = view::before(&index, &next);
                let restore = if !previous.is_empty() && current_dir != 0 {
                    index.rows.get(current_dir).and_then(|old|
                        next.rows.iter().position(|r| r.dir && r.path==old.path))
                } else { None };
                current_dir=restore.unwrap_or_default();
                index = Arc::new(next);
                duplicates = None;
                let root = &index.rows[0].path;
                recent.retain(|p| p != root);
                recent.insert(0, root.clone());
                recent.truncate(6);
                if let Ok(bytes) = serde_json::to_vec(&recent) {
                    let _ = fs::write(&history, bytes);
                }
                send("recent", json!(recent));
                send(
                    "scanned",
                    json!({"stats":index.summary(&previous),"disk":disk(root),"restore":current_dir}),
                );
            }
            Msg::Checked(Ok(matches)) => {
                busy = false;
                duplicates = Some(matches);
                send("checked", Value::Null);
            }
        }
    })
}
