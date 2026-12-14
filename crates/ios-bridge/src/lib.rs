//! Rust side of the Swift plugin. On other platforms every call reports that it needs iOS,
//! so the app still compiles and runs for development.

use std::path::PathBuf;

use serde::{de::DeserializeOwned, Deserialize, Serialize};
use tauri::{
    plugin::{Builder, TauriPlugin},
    AppHandle, Manager, Runtime,
};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_ios_bridge);

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Folder {
    pub linked: bool,
    pub name: Option<String>,
}

#[derive(Deserialize)]
struct Value<T> {
    value: T,
}

#[derive(Deserialize)]
struct Text {
    value: Option<String>,
}

#[derive(Deserialize)]
struct Saved {
    saved: bool,
}

#[derive(Serialize)]
struct Paths {
    paths: Vec<PathBuf>,
}

/// The remembered folder, unlocked for reading and writing.
#[derive(Debug, Clone, Deserialize)]
pub struct OpenFolder {
    pub path: PathBuf,
    pub name: String,
}

/// Swift's `invoke.resolve()` sends no body, which arrives as null.
#[derive(Deserialize)]
struct Nothing;

pub struct Bridge<R: Runtime> {
    #[cfg(target_os = "ios")]
    handle: tauri::plugin::PluginHandle<R>,
    #[cfg(not(target_os = "ios"))]
    _app: std::marker::PhantomData<fn() -> R>,
}

type Result<T> = std::result::Result<T, String>;

impl<R: Runtime> Bridge<R> {
    #[cfg(target_os = "ios")]
    async fn call<T: DeserializeOwned + Send + 'static>(&self, name: &str, args: impl Serialize) -> Result<T> {
        self.handle
            .run_mobile_plugin_async(name, args)
            .await
            .map_err(|e| match e {
                tauri::plugin::mobile::PluginInvokeError::InvokeRejected(r) => {
                    r.message.unwrap_or_else(|| "Something went wrong. Try again.".into())
                }
                other => other.to_string(),
            })
    }

    #[cfg(not(target_os = "ios"))]
    async fn call<T: DeserializeOwned + Send + 'static>(&self, _: &str, _: impl Serialize) -> Result<T> {
        Err("This only works on an iPhone or iPad.".into())
    }

    /// False if the user cancelled.
    pub async fn export_files(&self, paths: Vec<PathBuf>) -> Result<bool> {
        Ok(self.call::<Saved>("exportFiles", Paths { paths }).await?.saved)
    }
    pub async fn open_folder(&self) -> Result<OpenFolder> {
        self.call("openFolder", ()).await
    }
    pub async fn link_folder(&self) -> Result<Folder> {
        self.call("linkFolder", ()).await
    }
    pub async fn unlink_folder(&self) -> Result<Folder> {
        self.call("unlinkFolder", ()).await
    }
    pub async fn folder_status(&self) -> Result<Folder> {
        self.call("folderStatus", ()).await
    }
    pub async fn clipboard_has_link(&self) -> Result<bool> {
        Ok(self.call::<Value<bool>>("clipboardHasLink", ()).await?.value)
    }
    pub async fn clipboard_read(&self) -> Result<Option<String>> {
        Ok(self.call::<Text>("clipboardRead", ()).await?.value)
    }
    pub async fn clipboard_has_image(&self) -> Result<bool> {
        Ok(self.call::<Value<bool>>("clipboardHasImage", ()).await?.value)
    }
    /// Base64 JPEG.
    pub async fn clipboard_image(&self) -> Result<Option<String>> {
        Ok(self.call::<Text>("clipboardImage", ()).await?.value)
    }
    /// Returns once the user closes the page.
    pub async fn browse(&self, url: &str) -> Result<()> {
        #[derive(Serialize)]
        struct Args<'a> {
            url: &'a str,
        }
        self.call::<Nothing>("browse", Args { url }).await.map(drop)
    }
    pub async fn haptic(&self, kind: &str) -> Result<()> {
        #[derive(Serialize)]
        struct Args<'a> {
            kind: &'a str,
        }
        self.call::<Nothing>("haptic", Args { kind }).await.map(drop)
    }
    pub async fn working(&self, on: bool) -> Result<()> {
        #[derive(Serialize)]
        struct Args {
            on: bool,
        }
        self.call::<Nothing>("working", Args { on }).await.map(drop)
    }
    pub async fn open_spotify(&self) -> Result<()> {
        self.call::<Nothing>("openSpotify", ()).await.map(drop)
    }
}

pub trait BridgeExt<R: Runtime> {
    fn bridge(&self) -> tauri::State<'_, Bridge<R>>;
}

impl<R: Runtime> BridgeExt<R> for AppHandle<R> {
    fn bridge(&self) -> tauri::State<'_, Bridge<R>> {
        self.state::<Bridge<R>>()
    }
}

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("ios-bridge")
        .setup(|app, _api| {
            app.manage(Bridge::<R> {
                #[cfg(target_os = "ios")]
                handle: _api.register_ios_plugin(init_plugin_ios_bridge)?,
                #[cfg(not(target_os = "ios"))]
                _app: std::marker::PhantomData,
            });
            Ok(())
        })
        .build()
}
