//! Exposes the engine and the iOS bridge to the web view.

use std::sync::Arc;

use engine::{
    catalog::{Cover, Match},
    error::Error,
    folder,
    library::Song,
    sources::{Expanded, Link},
    AudioDetails, Engine, File, Finished, Job, Keep, Opened, Reopened,
};
use tauri::{
    ipc::{InvokeBody, Request, Response},
    AppHandle, Manager, State,
};
use tauri_plugin_ios_bridge::{BridgeExt, Folder, OpenFolder};

type Shared<'a> = State<'a, Arc<Engine>>;
type Result<T> = std::result::Result<T, Error>;

fn native(e: String) -> Error {
    Error::internal(e)
}

#[tauri::command]
fn identify(engine: Shared, url: String) -> Result<Link> {
    engine.identify(&url)
}

#[tauri::command]
async fn expand(engine: Shared<'_>, text: String) -> Result<Expanded> {
    engine.expand(&text).await
}

#[tauri::command]
async fn open_link(engine: Shared<'_>, url: String) -> Result<Opened> {
    engine.open_link(&url).await
}

/// File uploads arrive as a raw body with the name and item in headers, avoiding a huge JSON array.
fn upload(request: &Request<'_>) -> Result<(u64, String, Vec<u8>)> {
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(Error::internal("The file couldn’t be read."));
    };
    Ok((
        header("x-id").parse().unwrap_or(0),
        header("x-name").to_string(),
        bytes.clone(),
    ))
}

#[tauri::command]
async fn open_file(engine: Shared<'_>, request: Request<'_>) -> Result<(Opened, AudioDetails)> {
    let (_, name, bytes) = upload(&request)?;
    engine.open_file(&name, bytes).await
}

#[tauri::command]
async fn attach(engine: Shared<'_>, request: Request<'_>) -> Result<AudioDetails> {
    let (id, name, bytes) = upload(&request)?;
    engine.attach(id, &name, bytes).await
}

#[tauri::command]
async fn fetch(engine: Shared<'_>, id: u64) -> Result<AudioDetails> {
    engine.fetch(id).await
}

#[tauri::command]
async fn preview(engine: Shared<'_>, id: u64) -> Result<Response> {
    Ok(Response::new(engine.preview(id).await?.1))
}

#[tauri::command]
async fn lookup(engine: Shared<'_>, title: String, artist: String, duration: Option<f64>) -> Result<Option<Match>> {
    engine.lookup(&title, &artist, duration).await
}

#[tauri::command]
async fn images(engine: Shared<'_>, query: String, page: u32) -> Result<Vec<Cover>> {
    engine.images(&query, page).await
}

#[tauri::command]
async fn albums(engine: Shared<'_>, query: String) -> Result<Vec<Cover>> {
    engine.albums(&query).await
}

#[tauri::command]
async fn image(engine: Shared<'_>, url: String) -> Result<Response> {
    Ok(Response::new(engine.image(&url).await?))
}

#[tauri::command]
fn progress(engine: Shared, id: u64) -> f32 {
    engine.progress(id)
}

#[tauri::command]
async fn convert(engine: Shared<'_>, id: u64, job: Job) -> Result<Finished> {
    engine.convert(id, job).await
}

#[tauri::command]
fn close(engine: Shared, id: u64) {
    engine.close(id)
}

#[tauri::command]
async fn library(engine: Shared<'_>) -> Result<Vec<Song>> {
    engine.library()
}

#[tauri::command]
async fn keep(engine: Shared<'_>, id: u64, song: Keep) -> Result<Song> {
    engine.keep(id, song).await
}

#[tauri::command]
async fn reopen(engine: Shared<'_>, key: String) -> Result<Reopened> {
    engine.reopen(&key).await
}

#[tauri::command]
async fn thumb(engine: Shared<'_>, key: String) -> Result<Response> {
    Ok(Response::new(engine.thumb(&key)))
}

#[tauri::command]
async fn forget(engine: Shared<'_>, key: String) -> Result<()> {
    engine.forget(&key)
}

#[tauri::command]
async fn export_files(app: AppHandle, engine: Shared<'_>, ids: Vec<u64>) -> Result<bool> {
    let paths = ids
        .into_iter()
        .map(|id| engine.output(id))
        .collect::<Result<Vec<_>>>()?;
    app.bridge().export_files(paths).await.map_err(native)
}

/// Spotify's folder, unlocked by iOS.
async fn spotify(app: &AppHandle) -> Result<folder::Folder> {
    let OpenFolder { path, name } = app.bridge().open_folder().await.map_err(native)?;
    Ok(folder::Folder { path, name })
}

#[tauri::command]
async fn files(app: AppHandle, engine: Shared<'_>) -> Result<Vec<File>> {
    engine.files(&spotify(&app).await?).await
}

#[tauri::command]
async fn file_cover(app: AppHandle, engine: Shared<'_>, name: String) -> Result<Response> {
    Ok(Response::new(engine.file_cover(&spotify(&app).await?, &name).await?))
}

#[tauri::command]
async fn file_preview(app: AppHandle, engine: Shared<'_>, name: String) -> Result<Response> {
    Ok(Response::new(
        engine.file_preview(&spotify(&app).await?, &name).await?.1,
    ))
}

#[tauri::command]
async fn song_preview(engine: Shared<'_>, key: String) -> Result<Response> {
    Ok(Response::new(engine.song_preview(&key).await?.1))
}

#[tauri::command]
async fn open_from(app: AppHandle, engine: Shared<'_>, name: String) -> Result<(Opened, AudioDetails)> {
    engine.open_from(&spotify(&app).await?, &name).await
}

#[tauri::command]
async fn delete_file(app: AppHandle, engine: Shared<'_>, name: String) -> Result<()> {
    engine.delete_file(&spotify(&app).await?, &name)
}

/// With `replace`, songs already in the folder are updated rather than added again.
#[tauri::command]
async fn save_to_folder(app: AppHandle, engine: Shared<'_>, ids: Vec<u64>, replace: bool) -> Result<()> {
    engine.save(&spotify(&app).await?, &ids, replace).await
}

#[tauri::command]
async fn link_folder(app: AppHandle) -> Result<Folder> {
    app.bridge().link_folder().await.map_err(native)
}

#[tauri::command]
async fn unlink_folder(app: AppHandle) -> Result<Folder> {
    app.bridge().unlink_folder().await.map_err(native)
}

#[tauri::command]
async fn folder_status(app: AppHandle) -> Result<Folder> {
    app.bridge().folder_status().await.map_err(native)
}

#[tauri::command]
async fn clipboard_has_link(app: AppHandle) -> Result<bool> {
    app.bridge().clipboard_has_link().await.map_err(native)
}

#[tauri::command]
async fn clipboard_read(app: AppHandle) -> Result<Option<String>> {
    app.bridge().clipboard_read().await.map_err(native)
}

#[tauri::command]
async fn clipboard_has_image(app: AppHandle) -> Result<bool> {
    app.bridge().clipboard_has_image().await.map_err(native)
}

#[tauri::command]
async fn clipboard_image(app: AppHandle) -> Result<Option<String>> {
    app.bridge().clipboard_image().await.map_err(native)
}

#[tauri::command]
async fn browse(app: AppHandle, url: String) -> Result<()> {
    app.bridge().browse(&url).await.map_err(native)
}

#[tauri::command]
async fn haptic(app: AppHandle, kind: String) -> Result<()> {
    app.bridge().haptic(&kind).await.map_err(native)
}

#[tauri::command]
async fn working(app: AppHandle, on: bool) -> Result<()> {
    app.bridge().working(on).await.map_err(native)
}

#[tauri::command]
async fn open_spotify(app: AppHandle) -> Result<()> {
    app.bridge().open_spotify().await.map_err(native)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_ios_bridge::init())
        .setup(|app| {
            let paths = app.path();
            let library = paths.app_data_dir()?.join("library");
            app.manage(Arc::new(Engine::new(paths.app_cache_dir()?, library)?));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            identify,
            expand,
            open_link,
            open_file,
            attach,
            fetch,
            preview,
            lookup,
            images,
            albums,
            image,
            progress,
            convert,
            close,
            library,
            keep,
            reopen,
            thumb,
            forget,
            export_files,
            files,
            file_cover,
            file_preview,
            song_preview,
            open_from,
            delete_file,
            save_to_folder,
            link_folder,
            unlink_folder,
            folder_status,
            clipboard_has_link,
            clipboard_read,
            clipboard_has_image,
            clipboard_image,
            browse,
            haptic,
            working,
            open_spotify
        ])
        .run(tauri::generate_context!())
        .expect("failed to start Spotiload");
}
