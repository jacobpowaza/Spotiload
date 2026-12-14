//! Serves the engine over local HTTP so the UI can run in a desktop browser without Xcode.
//! `npm run dev:web` starts this alongside Vite, which proxies `/api` here.

use std::sync::{
    atomic::{AtomicBool, Ordering::Relaxed},
    Arc,
};

use engine::{error::Error, folder::Folder, Engine, Job};
use serde_json::{json, Value};
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

fn main() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let engine = {
        let dir = std::env::temp_dir().join("spotiload-dev");
        Arc::new(Engine::new(&dir, dir.join("library")).unwrap())
    };
    let server = Server::http("127.0.0.1:1421").expect("port 1421 is in use");
    println!("engine listening on http://127.0.0.1:1421");
    for req in server.incoming_requests() {
        let (engine, rt) = (engine.clone(), rt.handle().clone());
        std::thread::spawn(move || handle(&rt, &engine, req));
    }
}

static LINKED: AtomicBool = AtomicBool::new(false);

fn folder() -> Folder {
    Folder {
        path: std::env::temp_dir().join("spotiload-dev/Spotify"),
        name: "Spotify".into(),
    }
}

fn status() -> Value {
    let linked = LINKED.load(Relaxed);
    json!({ "linked": linked, "name": linked.then(|| folder().name) })
}

type Reply = Result<(Vec<u8>, &'static str), Error>;

fn json_reply(v: impl serde::Serialize) -> Reply {
    Ok((serde_json::to_vec(&v).map_err(Error::internal)?, "application/json"))
}

fn handle(rt: &tokio::runtime::Handle, engine: &Engine, mut req: Request) {
    let header = |name: &str| {
        req.headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
            .map(|h| h.value.to_string())
    };
    // A custom header forces a CORS preflight, so other websites can't drive this server.
    if header("x-ez-dev").is_none() || *req.method() != Method::Post {
        let _ = req.respond(Response::empty(403));
        return;
    }
    let (id, name) = (
        header("x-id").and_then(|v| v.parse().ok()),
        header("x-name").unwrap_or_default(),
    );
    let name = url::form_urlencoded::parse(format!("n={name}").as_bytes())
        .next()
        .map(|(_, v)| v.into_owned())
        .unwrap_or_default();
    let command = req.url().trim_start_matches("/api/").to_string();
    let mut body = Vec::new();
    let _ = req.as_reader().read_to_end(&mut body);
    let (status, bytes, mime) = match rt.block_on(run(engine, &command, id, &name, body)) {
        Ok((bytes, mime)) => (200, bytes, mime),
        Err(e) => (400, serde_json::to_vec(&e).unwrap(), "application/json"),
    };
    let _ = req.respond(
        Response::from_data(bytes)
            .with_status_code(StatusCode(status))
            .with_header(Header::from_bytes("content-type", mime).unwrap()),
    );
}

async fn run(engine: &Engine, command: &str, id: Option<u64>, name: &str, body: Vec<u8>) -> Reply {
    match command {
        "open_file" => return json_reply(engine.open_file(name, body).await?),
        "attach" => return json_reply(engine.attach(id.unwrap_or(0), name, body).await?),
        _ => {}
    }
    let mut a: Value = serde_json::from_slice(&body).map_err(Error::internal)?;
    let id = a["id"].as_u64().unwrap_or(0);
    let s = |k: &str| a[k].as_str().unwrap_or_default();
    match command {
        "identify" => json_reply(engine.identify(s("url"))?),
        "expand" => json_reply(engine.expand(s("text")).await?),
        "open_link" => json_reply(engine.open_link(s("url")).await?),
        "fetch" => json_reply(engine.fetch(id).await?),
        "preview" => engine.preview(id).await.map(|(mime, bytes)| (bytes, mime)),
        "lookup" => json_reply(engine.lookup(s("title"), s("artist"), a["duration"].as_f64()).await?),
        "images" => json_reply(
            engine
                .images(s("query"), a["page"].as_u64().unwrap_or(0) as u32)
                .await?,
        ),
        "albums" => json_reply(engine.albums(s("query")).await?),
        "image" => Ok((engine.image(s("url")).await?, "application/octet-stream")),
        "progress" => json_reply(engine.progress(id)),
        "convert" => {
            let job: Job = serde_json::from_value(a["job"].take()).map_err(Error::internal)?;
            json_reply(engine.convert(id, job).await?)
        }
        "close" => {
            engine.close(id);
            json_reply(json!(null))
        }
        "library" => json_reply(engine.library()?),
        "keep" => {
            let keep = serde_json::from_value(a["song"].take()).map_err(Error::internal)?;
            json_reply(engine.keep(id, keep).await?)
        }
        "reopen" => json_reply(engine.reopen(s("key")).await?),
        "thumb" => Ok((engine.thumb(s("key")), "image/jpeg")),
        "forget" => json_reply(engine.forget(s("key"))?),
        "song_preview" => engine.song_preview(s("key")).await.map(|(mime, bytes)| (bytes, mime)),
        // Stands in for Spotify's folder, which iOS asks the user to choose.
        "folder_status" => json_reply(status()),
        "link_folder" => {
            std::fs::create_dir_all(folder().path).map_err(Error::internal)?;
            LINKED.store(true, Relaxed);
            json_reply(status())
        }
        "unlink_folder" => {
            LINKED.store(false, Relaxed);
            json_reply(status())
        }
        "files" => json_reply(engine.files(&folder()).await?),
        "file_cover" => Ok((engine.file_cover(&folder(), s("name")).await?, "image/jpeg")),
        "file_preview" => engine
            .file_preview(&folder(), s("name"))
            .await
            .map(|(mime, bytes)| (bytes, mime)),
        "open_from" => json_reply(engine.open_from(&folder(), s("name")).await?),
        "delete_file" => json_reply(engine.delete_file(&folder(), s("name"))?),
        "save_to_folder" => {
            let ids: Vec<u64> = serde_json::from_value(a["ids"].take()).map_err(Error::internal)?;
            json_reply(engine.save(&folder(), &ids, a["replace"] == true).await?)
        }
        // Stands in for the native exporter: the browser downloads the file instead.
        "export_file" => Ok((
            std::fs::read(engine.output(id)?).map_err(Error::internal)?,
            "application/octet-stream",
        )),
        _ => Err(Error::internal(format!("unknown command {command}"))),
    }
}
