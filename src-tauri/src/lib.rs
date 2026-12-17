mod audio;
mod groq;
mod keys;
mod local;
mod paste;
mod store;

use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{TrayIcon, TrayIconBuilder};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;

struct App {
    http: reqwest::Client,
    rec: Mutex<Option<audio::Recorder>>,
    wav: Mutex<Option<Vec<u8>>>,
    tray: Mutex<Option<TrayIcon>>,
}

fn hook_on() -> bool {
    #[cfg(target_os = "macos")]
    return keys::mac::running();
    #[cfg(not(target_os = "macos"))]
    false
}

fn trusted() -> bool {
    #[cfg(target_os = "macos")]
    return keys::mac::trusted();
    #[cfg(not(target_os = "macos"))]
    true
}

/// Starts the talk-key tap as soon as Accessibility is granted; polls until then.
fn start_hook(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let app = app.clone();
        std::thread::spawn(move || loop {
            let a = app.clone();
            if keys::mac::start(move |active| { let _ = a.emit("hold", if active { "down" } else { "up" }); }) {
                let _ = app.emit("hook", true);
                return;
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(p),
    }
}

#[tauri::command]
fn state_load() -> Option<String> {
    store::load_in(&store::state_path(), |k| store::write_key(k).is_ok())
}

#[tauri::command]
fn state_save(json: String) -> Result<(), String> {
    store::save_in(&store::state_path(), &json)
}

/// Shows which key is saved without exposing it: "gsk_…abcd".
#[tauri::command]
fn key_hint() -> Option<String> {
    let k = store::read_key();
    (k.len() >= 12 && k.is_ascii()).then(|| format!("{}…{}", &k[..4], &k[k.len() - 4..]))
}

#[tauri::command]
fn key_has() -> bool {
    !store::read_key().is_empty()
}

#[tauri::command]
fn key_set(key: String) -> Result<bool, String> {
    let k = key.trim();
    if k.is_empty() {
        store::delete_key();
        return Ok(false);
    }
    store::write_key(k)?;
    Ok(true)
}

#[tauri::command]
fn env() -> Value {
    json!({ "platform": if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS }, "dir": store::dir(), "hook": hook_on(), "trusted": trusted(), "secure": true, "hookLib": cfg!(target_os = "macos") })
}

#[tauri::command]
fn request_accessibility() -> bool {
    #[cfg(target_os = "macos")]
    return keys::mac::prompt();
    #[cfg(not(target_os = "macos"))]
    true
}

#[tauri::command]
fn hold_set(codes: Vec<String>) -> usize {
    let mapped = keys::map_combo(&codes).unwrap_or_default();
    let n = mapped.len();
    #[cfg(target_os = "macos")]
    {
        let mut g = keys::mac::HOLD.lock().unwrap();
        g.get_or_insert_with(keys::Hold::default).set(mapped);
    }
    n
}

#[tauri::command]
fn mics() -> Vec<String> {
    audio::input_names()
}

/// Async so the first-run microphone prompt never blocks the window.
#[tauri::command]
async fn rec_start(app: AppHandle, st: State<'_, App>, mic: Option<String>) -> Result<(), String> {
    let old = st.rec.lock().unwrap().take();
    let a = app.clone();
    let rec = tauri::async_runtime::spawn_blocking(move || {
        if let Some(o) = old {
            let _ = o.stop();
        }
        audio::start(mic, move |lvl| { let _ = a.emit("level", lvl); })
    })
    .await
    .map_err(|e| e.to_string())??;
    if let Some(stale) = st.rec.lock().unwrap().replace(rec) {
        let _ = stale.stop();
    }
    Ok(())
}

#[tauri::command]
fn rec_stop(st: State<App>) -> Result<Value, String> {
    let r = st.rec.lock().unwrap().take().ok_or("Not recording")?;
    let (wav, secs) = r.stop()?;
    *st.wav.lock().unwrap() = Some(wav);
    Ok(json!({ "secs": secs }))
}

#[tauri::command]
fn rec_cancel(st: State<App>) {
    if let Some(r) = st.rec.lock().unwrap().take() {
        let _ = r.stop();
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SttOpts {
    engine: String,
    #[serde(default)]
    lang: String,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    model: String,
    #[serde(default)]
    local_fallback: bool,
    #[serde(default)]
    local_bin: String,
    #[serde(default)]
    local_model: String,
}

/// Runs whisper.cpp off the async workers; the temporary recording is deleted right after.
async fn run_local(o: &SttOpts, wav: Vec<u8>) -> Result<String, String> {
    let (bin, model, lang) = (expand(&o.local_bin), expand(&o.local_model), o.lang.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let path = store::dir().join("rec.wav");
        store::write_private(&path, &wav)?;
        let r = local::transcribe(&bin, &model, &path, &lang);
        let _ = std::fs::remove_file(&path);
        r
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Transcribes the last recording. Groq first (preferred model, then the other one);
/// when both are out of quota or offline, falls back to local whisper.cpp if it is set up.
#[tauri::command]
async fn stt(st: State<'_, App>, opts: SttOpts) -> Result<Value, String> {
    let wav = st.wav.lock().unwrap().clone().ok_or("No recording")?;
    if opts.engine == "local" {
        return Ok(match run_local(&opts, wav).await {
            Ok(t) => json!({ "text": t, "engine": "local" }),
            Err(e) => json!({ "error": e, "code": "LOCAL" }),
        });
    }
    let prompt: String = opts.prompt.chars().take(400).collect();
    match groq::transcribe(&st.http, groq::API, &store::read_key(), &wav, &opts.lang, &prompt, &opts.model).await {
        Ok(r) => Ok(json!({ "text": r.text, "model": r.model, "quota": r.quota, "engine": "groq" })),
        Err(e) => {
            let can_local = opts.local_fallback && local::check(&expand(&opts.local_bin), &expand(&opts.local_model)).is_ok();
            if can_local && (e.code == "QUOTA" || e.code == "NET") {
                return Ok(match run_local(&opts, wav).await {
                    Ok(t) => json!({ "text": t, "engine": "local", "note": e.message, "quota": e.quota }),
                    Err(le) => json!({ "error": le, "code": "LOCAL", "quota": e.quota }),
                });
            }
            Ok(json!({ "error": e.message, "code": e.code, "quota": e.quota }))
        }
    }
}

#[tauri::command]
async fn chat(st: State<'_, App>, prompt: String, big: bool) -> Result<Value, String> {
    let p: String = prompt.chars().take(40_000).collect();
    Ok(match groq::chat(&st.http, groq::API, &store::read_key(), &p, big).await {
        Ok(t) => json!({ "text": t }),
        Err(e) => json!({ "error": e.message, "code": e.code }),
    })
}

#[tauri::command]
async fn paste(text: String, enter: bool) -> Value {
    if text.len() > 100_000 {
        return json!({ "error": "text too long" });
    }
    if !hook_on() && !trusted() {
        return json!({ "error": "Allow Accessibility for Voxa first (Settings → Permissions)" });
    }
    match tauri::async_runtime::spawn_blocking(move || paste::paste(&text, enter)).await {
        Ok(Ok(())) => json!({ "ok": true }),
        Ok(Err(e)) => json!({ "error": e }),
        Err(e) => json!({ "error": e.to_string() }),
    }
}

#[tauri::command]
async fn selection() -> String {
    if !trusted() {
        return String::new();
    }
    tauri::async_runtime::spawn_blocking(paste::selection).await.unwrap_or_default()
}

#[tauri::command]
fn tray(st: State<App>, phase: String) {
    if let Some(t) = st.tray.lock().unwrap().as_ref() {
        let title = match phase.as_str() { "rec" => "● Rec", "busy" => "…", _ => "" };
        let _ = t.set_title(Some(title));
        let _ = t.set_tooltip(Some(if phase == "rec" { "Voxa — listening" } else { "Voxa — hold your talk key to dictate" }));
    }
}

#[tauri::command]
fn notify(app: AppHandle, body: String) {
    let b: String = body.chars().take(200).collect();
    let _ = app.notification().builder().title("Voxa").body(b).show();
}

#[tauri::command]
fn open_dir() -> Result<(), String> {
    let d = store::dir();
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("/usr/bin/open").arg(&d).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn win_show(app: AppHandle) {
    show(&app);
}

fn show(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .manage(App { http: reqwest::Client::new(), rec: Mutex::new(None), wav: Mutex::new(None), tray: Mutex::new(None) })
        .setup(|app| {
            let open = MenuItem::with_id(app, "open", "Open Voxa", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&open, &quit])?;
            let icon = tauri::image::Image::from_bytes(include_bytes!("../icons/tray.png"))?;
            let tray = TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Voxa — hold your talk key to dictate")
                .menu(&menu)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => show(app),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            *app.state::<App>().tray.lock().unwrap() = Some(tray);
            start_hook(app.handle());
            Ok(())
        })
        .on_window_event(|w, ev| {
            if let WindowEvent::CloseRequested { api, .. } = ev {
                api.prevent_close();
                let _ = w.hide();
            }
        })
        .invoke_handler(tauri::generate_handler![
            state_load, state_save, key_has, key_hint, key_set, env, request_accessibility, hold_set, mics,
            rec_start, rec_stop, rec_cancel, stt, chat, paste, selection, tray, notify, open_dir, win_show
        ])
        .run(tauri::generate_context!())
        .expect("error while running Voxa");
}
