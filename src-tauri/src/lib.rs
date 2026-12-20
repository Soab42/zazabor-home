mod ai;
mod alerts;
mod awake;
mod background;
mod brand;
mod cast;
mod clipboard;
mod content;
mod defaults;
mod desktop_notify;
mod dims;
mod download;
mod feedback;
mod fs;
mod git;
mod imaging;
mod lock;
mod mail;
mod meet;
mod messages;
mod migrate;
mod music;
mod notes;
mod office;
mod phoneapps;
mod phonelink;
mod remote;
mod photo;
mod programs;
mod protocol;
mod motion;
mod recorder;
mod scan;
mod sections;
mod signing;
mod statements;
mod term;
mod time;
mod tv;
mod update;
mod video;
mod videoedit;
mod wallet;
mod window_aspect;

use std::path::{Path, PathBuf};
use tauri::Manager;

/// Library commands refuse to run while the app is locked.
pub(crate) fn ensure_unlocked() -> Result<(), String> {
    if lock::is_locked() {
        Err("locked".into())
    } else {
        Ok(())
    }
}

#[tauri::command]
async fn scan_folder(path: String, recursive: Option<bool>) -> Result<Vec<scan::Folder>, String> {
    ensure_unlocked()?;
    let recursive = recursive.unwrap_or(true);
    tauri::async_runtime::spawn_blocking(move || {
        let folders = scan::scan(Path::new(&path), recursive);
        dims::save();
        folders
    })
    .await
    .map_err(|e| e.to_string())
}

fn library_cache_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|d| d.join("library.json"))
        .map_err(|e| e.to_string())
}

/// Scans this computer for photo folders and caches the result for the next launch.
#[tauri::command]
async fn discover_photos(app: tauri::AppHandle) -> Result<Vec<scan::Folder>, String> {
    ensure_unlocked()?;
    let roots = scan::discovery_roots(app.path().home_dir().ok());
    let cache = library_cache_path(&app)?;
    tauri::async_runtime::spawn_blocking(move || {
        let folders = scan::discover(&roots);
        dims::save();
        if let Ok(json) = serde_json::to_string(&folders) {
            if let Some(dir) = cache.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&cache, json);
        }
        folders
    })
    .await
    .map_err(|e| e.to_string())
}

/// Songs on this computer (the Music folder, plus Downloads and Desktop near the top).
#[tauri::command]
async fn discover_music(app: tauri::AppHandle) -> Result<Vec<scan::MusicFile>, String> {
    ensure_unlocked()?;
    let mut roots: Vec<(PathBuf, usize)> = Vec::new();
    if let Ok(music) = app.path().audio_dir() {
        roots.push((music, 8));
    }
    if let Ok(home) = app.path().home_dir() {
        roots.push((home.join("Music"), 8));
        roots.push((home.join("Downloads"), 3));
        roots.push((home.join("Desktop"), 2));
    }
    tauri::async_runtime::spawn_blocking(move || scan::discover_music(&roots))
        .await
        .map_err(|e| e.to_string())
}

/// YouTube's Audio Library: free music the user may download and use.
const AUDIO_LIBRARY_URL: &str = "https://www.youtube.com/audiolibrary";

pub(crate) fn open_with_system(target: &std::ffi::OsStr) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    std::process::Command::new(opener)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Opens the user's Music folder (creating it if needed), where downloaded songs belong.
#[tauri::command]
fn open_music_folder(app: tauri::AppHandle) -> Result<(), String> {
    let dir = app
        .path()
        .audio_dir()
        .or_else(|_| app.path().home_dir().map(|h| h.join("Music")))
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    open_with_system(dir.as_os_str())
}

/// Opens YouTube's Audio Library (royalty-free music) in the default browser.
#[tauri::command]
fn open_audio_library() -> Result<(), String> {
    open_with_system(std::ffi::OsStr::new(AUDIO_LIBRARY_URL))
}

/// The result of the previous discovery, so the gallery can appear instantly.
#[tauri::command]
fn cached_photos(app: tauri::AppHandle) -> Option<String> {
    ensure_unlocked().ok()?;
    std::fs::read_to_string(library_cache_path(&app).ok()?).ok()
}

#[tauri::command]
async fn photo_info(path: String) -> Result<imaging::PhotoInfo, String> {
    ensure_unlocked()?;
    tauri::async_runtime::spawn_blocking(move || imaging::photo_info(Path::new(&path)))
        .await
        .map_err(|e| e.to_string())?
}

/// Keeps a thumbnail the webview drew (a PDF's first page) in the render cache, where the `thumb`
/// route finds it next time. The JPEG is the raw request body; the `thumb` header says what it is
/// of, as `p=<path>&s=<size>` (URL-encoded).
#[tauri::command]
async fn thumb_store(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    ensure_unlocked()?;
    let tauri::ipc::InvokeBody::Raw(jpeg) = request.body() else {
        return Err("expected the thumbnail as the request body".into());
    };
    if jpeg.len() > 4 << 20 {
        return Err("thumbnail too large".into());
    }
    let query = request.headers().get("thumb").and_then(|v| v.to_str().ok()).unwrap_or("");
    let (mut path, mut size) = (None, 0u32);
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        match key.as_ref() {
            "p" => path = Some(PathBuf::from(value.into_owned())),
            "s" => size = value.parse().unwrap_or(0),
            _ => {}
        }
    }
    let path = path.ok_or("missing path")?;
    let jpeg = jpeg.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let dir = protocol::cache_dir().ok_or("cache unavailable")?;
        imaging::store_thumb(&path, size, dir, &jpeg)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "dir", "image", "audio", "file" or "missing" — used to route drag-and-drop and launch paths.
#[tauri::command]
fn path_kind(path: String) -> &'static str {
    let path = Path::new(&path);
    if path.is_dir() {
        "dir"
    } else if !path.is_file() {
        "missing"
    } else if scan::is_image(path) {
        "image"
    } else if scan::is_audio(path) {
        "audio"
    } else {
        "file"
    }
}

/// The file or folder the main window should open ("Open with"), once.
#[tauri::command]
fn launch_path() -> Option<String> {
    PENDING_PATH.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The file or folder the main window opens when it starts: this launch's, or one a later launch
/// handed over while no main window was open. Taken once.
static PENDING_PATH: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The file or folder on this launch's command line, as an absolute path.
fn launch_arg() -> Option<String> {
    let section = sections::requested();
    std::env::args()
        .skip(1)
        .filter(|a| !a.starts_with('-') && section.as_deref() != Some(a.as_str()))
        .map(PathBuf::from)
        .find(|p| p.exists())
        .and_then(|p| std::fs::canonicalize(&p).ok().or(Some(p)))
        .map(|p| p.to_string_lossy().into_owned())
}

/// The main window (tauri.conf.json describes it but leaves making it to here).
/// Whether a window may go to this address: only the app's own pages. Nothing a window shows
/// (a mail message, a document) can take it to a web page; links open in the browser instead.
fn stays_in_app(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" | "about" | "blob" | "data" | "cs" => true,
        "http" | "https" => url.host_str().is_some_and(|host| host == "localhost" || host == "127.0.0.1" || host.ends_with(".localhost")),
        _ => false,
    }
}

fn build_main(app: &tauri::AppHandle) -> Result<(), String> {
    let config = app.config().app.windows.iter().find(|w| w.label == "main").cloned().ok_or("tauri.conf.json has no main window")?;
    let window = tauri::WebviewWindowBuilder::from_config(app, &config).map_err(|e| e.to_string())?.on_navigation(stays_in_app).build().map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    window.with_webview(enable_cors_for_cs_scheme).map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    Ok(())
}

/// A later launch of Zazabor: shows the main window (making it again if it was closed while
/// Zazabor kept running in the background) and opens `path` there.
pub(crate) fn show_main(app: &tauri::AppHandle, path: Option<String>) {
    use tauri::Emitter;
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        if let Some(path) = path {
            let _ = window.emit("open-path", path);
        }
        return;
    }
    *PENDING_PATH.lock().unwrap_or_else(|e| e.into_inner()) = path;
    if let Err(err) = build_main(app) {
        eprintln!("Could not open Zazabor Home's window: {err}");
    }
}

fn config_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    app.path()
        .app_config_dir()
        .map(|d| d.join("config.json"))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn load_config(app: tauri::AppHandle) -> Option<String> {
    std::fs::read_to_string(config_path(&app).ok()?).ok()
}

#[tauri::command]
fn save_config(app: tauri::AppHandle, json: String) -> Result<(), String> {
    let path = config_path(&app)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

/// Opens another Zazabor window on a module (and, for Files, a folder): the same app with its own
/// workspace. The page reads where to start from `window.__ZAZABOR_WINDOW__`. `siblings` are the
/// files a window for one file browses through, in order (the pictures of the folder it came from).
#[tauri::command]
async fn open_window(
    app: tauri::AppHandle,
    module: String,
    path: Option<String>,
    siblings: Option<Vec<String>>,
    shape: Option<String>,
    title: Option<String>,
    phone_id: Option<String>,
) -> Result<(), String> {
    new_window_shaped(&app, &module, path, siblings, shape.as_deref(), title, phone_id)
}

/// See `open_window`.
pub(crate) fn new_window(
    app: &tauri::AppHandle,
    module: &str,
    path: Option<String>,
    siblings: Option<Vec<String>>,
) -> Result<(), String> {
    new_window_shaped(app, module, path, siblings, None, None, None)
}

/// The size of a phone-screen window (`shape` "phone"): portrait, as tall as the monitor allows
/// (at most 860), freely resizable down to a small one.
fn phone_window_size(app: &tauri::AppHandle) -> (f64, f64) {
    let monitor_height = app
        .primary_monitor()
        .ok()
        .flatten()
        .map(|m| m.size().height as f64 / m.scale_factor())
        .unwrap_or(1080.0);
    let height = (monitor_height * 0.82).clamp(420.0, 860.0).round();
    ((height * 0.49).round().max(240.0), height)
}

/// `new_window` with a `shape`: "phone" is a small portrait window for a phone's screen (only the
/// picture; the page sizes and keeps its shape). Anything else is the usual window. `title`
/// replaces "Zazabor Home".
pub(crate) fn new_window_shaped(
    app: &tauri::AppHandle,
    module: &str,
    path: Option<String>,
    siblings: Option<Vec<String>>,
    shape: Option<&str>,
    title: Option<String>,
    phone_id: Option<String>,
) -> Result<(), String> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(2);
    let label = format!("window-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    let start = serde_json::json!({ "module": module, "path": path, "siblings": siblings, "shape": shape, "phoneId": phone_id });
    let phone = shape == Some("phone");
    let ((width, height), (min_width, min_height)) = if phone {
        (phone_window_size(app), (240.0, 420.0))
    } else {
        ((1280.0, 820.0), (860.0, 560.0))
    };
    let window = tauri::WebviewWindowBuilder::new(app, label, tauri::WebviewUrl::App("index.html".into()))
        .on_navigation(stays_in_app)
        .title(title.as_deref().unwrap_or("Zazabor Home"))
        .inner_size(width, height)
        .min_inner_size(min_width, min_height)
        .background_color(tauri::webview::Color(0x0e, 0x0f, 0x11, 0xff))
        .initialization_script(format!("window.__ZAZABOR_WINDOW__ = {start};"))
        .build()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "linux")]
    window.with_webview(enable_cors_for_cs_scheme).map_err(|e| e.to_string())?;
    #[cfg(not(target_os = "linux"))]
    let _ = window;
    Ok(())
}

/// Lets the frontend print to the terminal, which is where `tauri dev` users look.
#[tauri::command]
fn log(level: String, message: String) {
    eprintln!("[web:{level}] {message}");
}

/// WebKitGTK only honours CORS headers on custom schemes registered as CORS-enabled. Without
/// this, `cs://` images taint canvases and WebGL refuses to upload them as textures.
#[cfg(target_os = "linux")]
fn enable_cors_for_cs_scheme(webview: tauri::webview::PlatformWebview) {
    use webkit2gtk::{SecurityManagerExt, WebContextExt, WebViewExt};
    if let Some(security) = webview.inner().context().and_then(|c| c.security_manager()) {
        security.register_uri_scheme_as_cors_enabled("cs");
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // One Zazabor at a time (two would overwrite each other's notes and time): with Zazabor
    // already running, `zazabor --new-note` / `--clipboard` and plain launches go to it, and a
    // second `--background` has nothing to do. `--quit` only asks the running one to quit.
    if notes::quick::quit_requested() {
        notes::quick::forward_quit();
        return;
    }
    if let Some(section) = sections::requested() {
        // `--open <section>` (the section apps in the app menu): a window on it, here or in the running one.
        if notes::quick::forward_open(&section) {
            return;
        }
    } else if notes::quick::requested() {
        if notes::quick::forward() {
            return;
        }
    } else if background::requested() {
        if notes::quick::running() {
            return;
        }
    } else if notes::quick::forward_show(launch_arg().as_deref()) {
        return;
    }
    *PENDING_PATH.lock().unwrap_or_else(|e| e.into_inner()) = launch_arg();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .register_asynchronous_uri_scheme_protocol("cs", |_ctx, request, responder| {
            protocol::handle(request, responder)
        })
        .setup(|app| {
            // Clicks on Zazabor's desktop notifications arrive on the main loop.
            desktop_notify::init();
            let cache = app.path().app_cache_dir()?;
            if migrate::run(&app.path().app_config_dir()?, &app.path().app_data_dir()?, &cache) {
                // The first start after the rename from CorePro: its login entry and desktop
                // shortcuts become Zazabor's.
                background::adopt_old_entry();
                notes::quick::adopt_old_shortcuts();
            }
            // Zazabor became Zazabor Home: an installed copy renames its menu entry and icons.
            std::thread::spawn(brand::refresh);
            protocol::init(cache.join("renders"));
            dims::init(cache.join("dimensions.json"));
            lock::init(app.path().app_config_dir()?);
            notes::init(app.handle().clone(), app.path().app_data_dir()?);
            clipboard::init(app.handle().clone(), app.path().app_data_dir()?);
            notes::quick::serve(app.handle().clone());
            time::init(app.handle().clone(), app.path().app_data_dir()?);
            wallet::init(app.handle().clone(), app.path().app_data_dir()?);
            mail::init(app.handle().clone(), app.path().app_data_dir()?);
            office::init(app.path().app_data_dir()?);
            statements::init(app.handle().clone(), app.path().app_config_dir()?, app.path().app_data_dir()?);
            recorder::init(&app.path().app_data_dir()?);
            cast::init(app.handle().clone(), app.path().app_data_dir()?);
            phonelink::init(app.handle().clone(), app.path().app_data_dir()?);
            meet::init(app.handle().clone(), app.path().app_data_dir()?);
            messages::init(app.handle().clone(), app.path().app_data_dir()?);
            tv::init(app.handle().clone(), app.path().app_data_dir()?, app.path().app_cache_dir()?);
            phonelink::hfp::init(app.handle().clone());
            remote::init(app.handle().clone(), app.path().app_data_dir()?);
            // The alerts window (calls and messages in the corner of the screen) exists whenever
            // Zazabor runs, the background mode included.
            alerts::init(app.handle().clone(), app.path().app_data_dir()?);
            // A quick note (`--new-note`) starts with only the note, the clipboard (`--clipboard`)
            // with only the Win+V popup, `--background` with no window at all; otherwise the main
            // window.
            if notes::quick::clipboard_requested() {
                clipboard::popup::show(app.handle())?;
            } else if notes::quick::record_requested() {
                recorder::show_window(app.handle())?;
            } else if let Some(section) = sections::requested() {
                new_window(app.handle(), &section, None, None)?;
            } else if notes::quick::requested() {
                notes::quick::new_note(app.handle());
            } else if !background::requested() {
                build_main(app.handle())?;
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Destroyed = event {
                background::window_destroyed(window.app_handle(), window.label());
                video::window_closed(window.label());
                term::window_closed(window.label());
                awake::window_closed(window.label());
                // The alerts window never ends Zazabor's life: without any other window, and not in
                // the background mode, Zazabor exits as it did before that window existed.
                let label = window.label();
                let app = window.app_handle();
                if label != alerts::LABEL && !remote::ui::is_ui(label) && !background::keep_running() && !app.webview_windows().keys().any(|l| l != label && l != alerts::LABEL && !remote::ui::is_ui(l)) {
                    app.exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            scan_folder,
            discover_photos,
            discover_music,
            open_music_folder,
            open_audio_library,
            cached_photos,
            defaults::defaults_state,
            mail::mail_overview,
            mail::mail_start,
            mail::mail_unread,
            mail::mail_sync,
            mail::mail_discover,
            mail::mail_account_save,
            mail::mail_account_remove,
            mail::mail_oauth_state,
            mail::mail_oauth_client,
            mail::mail_oauth_signin,
            mail::mail_oauth_cancel,
            mail::mail_threads,
            mail::mail_thread,
            mail::mail_body,
            mail::mail_attachment,
            mail::mail_contacts,
            mail::mail_older,
            mail::mail_flag,
            mail::mail_move,
            mail::mail_move_undo,
            mail::mail_read_all,
            mail::mail_send,
            mail::mail_drafts,
            mail::mail_draft_save,
            mail::mail_draft_delete,
            programs::programs_list,
            programs::programs_plan,
            programs::programs_uninstall,
            programs::programs_open,
            programs::programs_dry_run,
            feedback::system_details,
            defaults::defaults_set,
            sections::sections_sync,
            content::content_catalog,
            content::content_fetch,
            content::content_read,
            content::content_usage,
            content::content_clear,
            update::update_check,
            update::update_install,
            update::update_progress,
            update::update_restart,
            music::music_play,
            music::music_pause,
            music::music_resume,
            music::music_volume,
            music::music_stop,
            music::music_position,
            lock::lock_status,
            lock::lock_now,
            open_window,
            awake::awake_set,
            awake::awake_active,
            notes::notes_list,
            notes::notes_get,
            notes::notes_create,
            notes::notes_update,
            notes::notes_delete,
            notes::notes_restore,
            notes::notes_purge,
            notes::notes_window,
            notes::notes_set_window,
            notes::notes_open,
            notes::notes_reopen,
            notes::notes_show_list,
            notes::quick::notes_shortcut,
            notes::quick::notes_set_shortcut,
            notes::sync::notes_sync_status,
            notes::sync::notes_sync_set_folder,
            notes::sync::notes_sync_now,
            time::time_data,
            time::time_project_hours,
            time::time_check_in,
            time::time_check_out,
            time::time_start,
            time::time_begin,
            time::time_stop,
            time::time_add,
            time::time_edit,
            time::time_delete,
            time::time_task_add,
            time::time_task_edit,
            time::time_report,
            time::time_report_save,
            // wallet (keep this block's commands together)
            wallet::wallet_state,
            wallet::wallet_account_save,
            wallet::wallet_account_archive,
            wallet::wallet_account_delete,
            wallet::wallet_rate_set,
            wallet::wallet_category_save,
            wallet::wallet_category_delete,
            wallet::wallet_tx_list,
            wallet::wallet_tx_save,
            wallet::wallet_tx_delete,
            wallet::wallet_tx_set_category,
            wallet::wallet_transfer_save,
            wallet::wallet_transfer,
            wallet::wallet_parse,
            wallet::wallet_budgets,
            wallet::wallet_budget_set,
            wallet::wallet_budgets_copy,
            wallet::wallet_by_category,
            wallet::wallet_months,
            wallet::wallet_backups,
            wallet::wallet_backup_now,
            wallet::wallet_backup_restore,
            wallet::wallet_category_archive,
            wallet::wallet_budget_rollover,
            wallet::wallet_bills,
            wallet::wallet_bill_save,
            wallet::wallet_bill_pause,
            wallet::wallet_bill_delete,
            wallet::wallet_bill_pay,
            wallet::wallet_bill_skip,
            wallet::wallet_cards,
            wallet::wallet_plans,
            wallet::wallet_plan,
            wallet::wallet_plan_preview,
            wallet::wallet_plan_save,
            wallet::wallet_plan_pay,
            wallet::wallet_plan_delete,
            wallet::wallet_plan_payment_save,
            wallet::wallet_plan_import,
            wallet::wallet_fdrs,
            wallet::wallet_fdr_save,
            wallet::wallet_fdr_receive,
            wallet::wallet_fdr_delete,
            wallet::wallet_plan_payment_delete,
            wallet::wallet_rate_change_save,
            wallet::wallet_rate_change_delete,
            wallet::wallet_receipts,
            wallet::wallet_receipt_attach,
            wallet::wallet_receipt_remove,
            wallet::wallet_import_preview,
            wallet::wallet_import_commit,
            wallet::wallet_import_undo,
            wallet::wallet_import_batches,
            wallet::wallet_profiles,
            wallet::wallet_profile_save,
            wallet::wallet_profile_delete,
            wallet::wallet_rules,
            wallet::wallet_rule_save,
            wallet::wallet_rule_delete,
            wallet::wallet_export,
            wallet::wallet_earnings,
            wallet::wallet_project_rate_set,
            wallet::wallet_earnings_post,
            wallet::wallet_sync_info,
            wallet::wallet_sync_invite,
            phoneapps::qr_svg,
            window_aspect::window_aspect,
            phoneapps::phone_apps_info,
            wallet::wallet_sync_cancel_invite,
            wallet::wallet_sync_join,
            wallet::wallet_sync_now,
            wallet::wallet_sync_forget,
            // office
            office::office_read,
            office::office_write,
            office::sheet_open,
            office::sheet_save,
            office::office_recovery_save,
            office::office_recovery_list,
            office::office_recovery_read,
            office::office_recovery_delete,
            background::app_background,
            background::app_set_background,
            background::app_quit,
            // pdf (keep this block's commands together)
            office::pdf_signatures::pdf_signatures,
            office::pdf_signatures::pdf_signature_add,
            office::pdf_signatures::pdf_signature_delete,
            office::pdf_tools::pdf_edit,
            office::pdf_tools::pdf_ghostscript,
            office::pdf_tools::pdf_compress_ghostscript,
            office::pdf_tools::pdf_sign,
            office::pdf_tools::pdf_verify_signatures,
            office::pdf_tools::pdf_cert_info,
            office::pdf_tools::pdf_edit_noted,
            office::pdf_tools::pdf_pdfium,
            office::pdf_tools::pdf_text_line,
            office::pdf_ocr::pdf_ocr_languages,
            office::pdf_ocr::pdf_ocr_download,
            office::pdf_ocr::pdf_ocr_cancel,
            office::pdf_ocr::pdf_ocr_remove,
            office::pdf_ocr::pdf_ocr_data,
            office::pdf_convert::pdf_libreoffice,
            office::pdf_convert::pdf_convert_libreoffice,
            // photo (keep this block's commands together)
            photo::photo_decode,
            photo::photo_encode,
            photo::photo_copy_path,
            photo::photo_project_save,
            photo::photo_project_open,
            photo::photo_read_file,
            photo::photo_write_file,
            photo::photo_raw_info,
            photo::photo_raw_develop,
            photo::photo_raw_preview,
            photo::photo_ai_models,
            photo::photo_ai_download,
            photo::photo_ai_cancel,
            photo::photo_ai_remove,
            photo::photo_ai_subject,
            photo::photo_ai_sam_embed,
            photo::photo_ai_sam_mask,
            photo::photo_ai_inpaint,
            // video editor (keep this block's commands together)
            videoedit::videoedit_probe,
            videoedit::videoedit_frame,
            videoedit::videoedit_release,
            videoedit::videoedit_strip,
            videoedit::videoedit_audio,
            videoedit::videoedit_encoders,
            videoedit::videoedit_export_begin,
            videoedit::videoedit_export_audio,
            videoedit::videoedit_export_frame,
            videoedit::videoedit_export_finish,
            videoedit::videoedit_export_cancel,
            videoedit::videoedit_project_save,
            videoedit::videoedit_project_open,
            videoedit::videoedit_relink,
            videoedit::videoedit_recovery_save,
            videoedit::videoedit_recovery_list,
            videoedit::videoedit_recovery_read,
            videoedit::videoedit_recovery_delete,
            videoedit::videoedit_write_text,
            videoedit::videoedit_record_start,
            videoedit::videoedit_record_level,
            videoedit::videoedit_record_stop,
            videoedit::videoedit_caption_models,
            videoedit::videoedit_caption_model_download,
            videoedit::videoedit_caption_model_cancel,
            videoedit::videoedit_caption_model_remove,
            videoedit::videoedit_captions_start,
            videoedit::videoedit_captions_poll,
            videoedit::videoedit_captions_cancel,
            videoedit::videoedit_codecs_install,
            videoedit::videoedit_sounds,
            // recorder (keep this block's commands together)
            recorder::recorder_sources,
            recorder::recorder_still,
            recorder::recorder_area_still,
            recorder::recorder_start,
            recorder::recorder_status,
            recorder::recorder_take_finished,
            recorder::recorder_pause,
            recorder::recorder_resume,
            recorder::recorder_mute,
            recorder::recorder_stop,
            recorder::recorder_discard,
            recorder::recorder_pick_area,
            recorder::recorder_area_done,
            recorder::recorder_watch,
            recorder::recorder_unwatch,
            recorder::recorder_list,
            recorder::recorder_keep,
            recorder::recorder_delete,
            recorder::recorder_copy_file,
            recorder::recorder_trim,
            recorder::recorder_meter_start,
            recorder::recorder_meter_stop,
            recorder::recorder_shortcut,
            recorder::recorder_set_shortcut,
            // statements (keep this block's commands together)
            statements::statement_read,
            statements::statement_from_items,
            statements::statement_save_xlsx,
            statements::statement_tables_xlsx,
            statements::statement_ai,
            statements::statement_ai_cancel,
            statements::statement_stage,
            statements::ai_state_get,
            statements::ai_settings_set,
            statements::ai_key_set,
            statements::ai_key_clear,
            statements::ai_test,
            // motion templates (keep this block's commands together)
            motion::motion_pack,
            motion::motion_unpack,
            motion::motion_asset_store,
            motion::motion_assets_delete,
            motion::motion_kit_read,
            motion::motion_kit_write,
            // clipboard
            clipboard::clipboard_list,
            clipboard::clipboard_pin,
            clipboard::clipboard_delete,
            clipboard::clipboard_clear,
            clipboard::clipboard_set_settings,
            clipboard::clipboard_use,
            clipboard::clipboard_type,
            clipboard::clipboard_popup,
            clipboard::clipboard_popup_hide,
            clipboard::clipboard_show_section,
            clipboard::clipboard_shortcut,
            clipboard::clipboard_set_shortcut,
            term::term_spawn,
            term::term_write,
            term::term_resize,
            term::term_kill,
            term::term_info,
            term::term_shells,
            git::git_status,
            git::git_show,
            git::git_stage,
            git::git_unstage,
            git::git_discard,
            git::git_commit,
            git::git_push,
            git::git_pull,
            git::git_branches,
            git::git_checkout,
            git::git_init,
            lock::unlock,
            lock::confirm_identity,
            lock::set_lock,
            photo_info,
            thumb_store,
            path_kind,
            launch_path,
            load_config,
            save_config,
            log,
            fs::fs_list,
            fs::fs_stat,
            fs::fs_titles,
            fs::fs_places,
            fs::fs_volumes,
            fs::fs_watch,
            fs::fs_unwatch,
            fs::fs_open_default,
            // video
            video::video_open,
            cast::cast_receiver_start,
            cast::cast_receiver_stop,
            cast::cast_receiver_info,
            cast::cast_pending,
            cast::cast_taken,
            cast::cast_decline,
            cast::cast_end,
            cast::cast_youtube_code,
            cast::cast_hostname,
            video::video_set_paused,
            video::video_stop,
            video::video_seek,
            video::video_set_volume,
            video::video_set_muted,
            video::video_set_rate,
            video::video_set_audio_track,
            video::video_set_subtitle_track,
            video::video_add_subtitle,
            video::video_state,
            video::video_list,
            // phone link
            phonelink::phone_state,
            phonelink::phone_link_enable,
            phonelink::phone_pair_answer,
            phonelink::phone_forget,
            phonelink::phone_rename,
            phonelink::phone_threads,
            phonelink::phone_thread,
            phonelink::phone_sms_send,
            phonelink::phone_calls,
            phonelink::phone_contacts,
            phonelink::phone_contact_photo,
            phonelink::phone_wallpaper,
            phonelink::phone_notifs,
            phonelink::phone_notif_dismiss,
            phonelink::phone_notif_action,
            phonelink::phone_photos,
            phonelink::phone_photo_view,
            phonelink::phone_files,
            phonelink::phone_download,
            phonelink::phone_upload,
            phonelink::phone_file_delete,
            phonelink::phone_transfers,
            phonelink::phone_transfer_cancel,
            phonelink::phone_ring,
            phonelink::phone_mirror,
            phonelink::phone_clip_share,
            phonelink::phone_link_call,
            remote::remote_settings,
            remote::remote_set_settings,
            remote::remote_internet_status,
            remote::remote_internet_test,
            remote::remote_answer,
            remote::remote_stop,
            remote::remote_ui_state,
            remote::remote_active,
            remote::phone_control_start,
            remote::phone_control,
            remote::phone_control_stop,
            phonelink::phone_sms_read,
            phonelink::phone_set_pc_name,
            phonelink::hfp::phone_bt_state,
            phonelink::hfp::phone_bt_enable,
            phonelink::hfp::phone_bt_connect,
            phonelink::hfp::phone_bt_settings,
            phonelink::hfp::phone_call_dial,
            phonelink::hfp::phone_call_answer,
            phonelink::hfp::phone_call_hangup,
            phonelink::hfp::phone_call_decline,
            phonelink::hfp::phone_call_dtmf,
            phonelink::hfp::phone_call_hold,
            phonelink::hfp::phone_call_audio,
            phonelink::hfp::phone_call_mute,
            phonelink::hfp::phone_call_volume,
            meet::meet_state,
            meet::meet_list,
            meet::meet_create,
            meet::meet_update,
            meet::meet_delete,
            meet::meet_join_url,
            meet::meet_open,
            meet::meet_invite,
            meet::meet_end,
            meet::meet_recordings,
            meet::meet_recording_delete,
            meet::meet_ai_settings,
            meet::meet_ai_set_settings,
            meet::meet_ai_status,
            meet::meet_ai_models,
            meet::meet_ai_model_download,
            meet::meet_ai_model_cancel,
            meet::meet_ai_model_remove,
            meet::meet_ai_run,
            meet::meet_ai_cancel,
            meet::meet_ai_off,
            meet::meet_ai_cloud_state,
            meet::meet_ai_cloud_key_set,
            meet::meet_ai_cloud_key_clear,
            meet::meet_ai_cloud_test,
            meet::meet_transcript,
            meet::meet_notes,
            meet::meet_notes_save,
            meet::meet_tunnel,
            meet::meet_settings,
            meet::meet_domain,
            meet::meet_domain_test,
            messages::msg_state,
            messages::msg_add,
            messages::msg_update,
            messages::msg_reorder,
            messages::msg_remove,
            messages::msg_show,
            messages::msg_hide,
            messages::msg_rect,
            messages::msg_reload,
            messages::msg_hibernate,
            messages::msg_open_external,
            messages::msg_open_browser_window,
            messages::msg_browser_name,
            messages::msg_snapshot,
            messages::msg_settings,
            messages::msg_data_size,
            messages::msg_clear_data,
            messages::msg_start,
            alerts::alerts_state,
            alerts::alerts_ready,
            alerts::alerts_resize,
            alerts::alerts_hover,
            alerts::alerts_dismiss,
            alerts::alerts_answer,
            alerts::alerts_decline,
            alerts::alerts_reply,
            alerts::alerts_call_message,
            alerts::alerts_call,
            alerts::alerts_read,
            alerts::alerts_open,
            alerts::alerts_hotkey,
            alerts::alerts_settings,
            alerts::alerts_set_settings,
            tv::tv_discover,
            tv::tv_state,
            tv::tv_start,
            tv::tv_resolve,
            tv::tv_episodes,
            tv::tv_home,
            tv::tv_items,
            tv::tv_played,
            tv::tv_mark,
            tv::tv_by_urls,
            tv::download::tv_dl_dir,
            tv::download::tv_dl_add,
            tv::download::tv_dl_list,
            tv::download::tv_dl_pause,
            tv::download::tv_dl_resume,
            tv::download::tv_dl_remove,
            tv::external::tv_vlc_available,
            tv::external::tv_open_vlc,
            tv::tv_cache_info,
            tv::tv_clear_cache,
            tv::tv_live_refresh,
            tv::tv_live_channels,
            tv::tv_live_fav,
            tv::tv_live_watched,
            tv::tv_live_logo,
            tv::tv_live_probe,
            // file operations
            fs::fs_copy,
            fs::fs_move,
            fs::fs_trash,
            fs::fs_trash_restore,
            fs::fs_delete,
            fs::fs_empty_trash,
            fs::fs_job_resolve,
            fs::fs_job_cancel,
            fs::fs_rename,
            fs::fs_new_folder,
            fs::fs_duplicate,
            fs::fs_undo,
            // quick look and info
            fs::fs_read_text,
            fs::fs_write_text,
            fs::fs_read_binary,
            fs::fs_info,
            fs::fs_folder_size,
            fs::fs_folder_size_cancel,
            fs::fs_tags_get,
            fs::fs_tags_set,
            // phones and network
            fs::fs_mounts,
            fs::fs_mount_uri,
            fs::fs_unmount,
            fs::fs_eject,
            // search and tools
            fs::fs_search,
            fs::fs_search_cancel,
            fs::fs_compress,
            fs::fs_extract,
            fs::fs_apps_for,
            fs::fs_open_with,
            fs::fs_set_default_app,
            fs::fs_open_terminal,
            // video: side panel
            video::fx::video_eq_info,
            video::fx::video_set_equalizer,
            video::fx::video_set_audio_delay,
            video::fx::video_set_subtitle_delay,
            video::fx::video_file_hash,
            video::fx::video_online_request,
            video::fx::video_online_download,
            video::tracks::video_video_tracks,
            video::tracks::video_set_video_track,
            video::meta::video_meta,
            video::embedded_subs::video_embedded_subtitles,
            // video: chrome and quick access
            video::audio_out::video_audio_devices,
            video::audio_out::video_set_audio_device,
            video::chapters::video_chapters,
            video::chapters::video_set_chapter,
            video::sprite::video_sprite_start,
            video::sprite::video_sprite_stop,
            // video: library
            video::library::video_library,
            video::library::video_library_refresh,
            video::library::video_library_meta,
            video::music::music_library,
            video::music::music_library_refresh,
            video::streams::streams_import,
            video::streams::streams_channels,
            video::streams::streams_forget,
            // video: open, convert, cast
            video::capture::video_capture_devices,
            video::capture::video_resolve_playlist,
            video::convert::video_convert_start,
            video::convert::video_convert_cancel,
            video::convert::video_convert_jobs,
            video::convert::video_convert_clear,
            video::options::video_set_options,
            video::renderers::video_cast_discover,
            video::renderers::video_cast_state,
            video::renderers::video_cast_to,
            video::renderers::video_cast_stop_discovery
        ])
        .build(tauri::generate_context!())
        .expect("error while running Zazabor Home")
        .run(|_, event| match event {
            // The last window closed: in the background mode Zazabor keeps running (for the
            // clipboard history); a later launch shows the window again.
            tauri::RunEvent::ExitRequested { code: None, api, .. } if background::keep_running() => api.prevent_exit(),
            tauri::RunEvent::Exit => clipboard::on_exit(),
            _ => {}
        });
}
