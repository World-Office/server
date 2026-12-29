//! Cloud plugin store — wo-docserver installs, enables/disables and serves
//! plugin **bundles** over `/api/plugins`, so the editors can host
//! third-party add-ins (the `plugin-sdk` scaffolder emits bundles of this
//! exact shape: a zip with a `manifest.json` plus a runtime `entry.js`).
//!
//! A *bundle* is a zip archive carrying a [`PluginManifest`] (id, name,
//! version, description) and the plugin's runtime payload. The store keeps
//! each installed bundle exploded under a plugin directory
//! (`{data_dir}/plugins/{id}/`), one folder per plugin id:
//!
//! ```text
//! {data_dir}/plugins/
//!   {id}/manifest.json      # PluginManifest — id/name/version/description/entry
//!   {id}/entry.js           # the bundle's runtime entry (served to the editor)
//!   {id}/…                  # any remaining bundle assets
//!   {id}.disabled           # marker file: present = plugin disabled
//! ```
//!
//! The store is filesystem-backed (installs survive a restart) and each
//! mutation is atomic enough for a catalog of a few dozen add-ins: install
//! extracts into an invisible staging folder, validates the manifest, then
//! renames it into place; uninstall removes the folder and the marker.
//!
//! Endpoints (registered in [`crate::create_app`]):
//! - `GET    /api/plugins`                  list installed plugins + enabled state
//! - `POST   /api/plugins/install`          install a plugin bundle zip (raw body)
//! - `POST   /api/plugins/{id}/enable`      enable an installed plugin
//! - `POST   /api/plugins/{id}/disable`     disable an installed plugin
//! - `DELETE /api/plugins/{id}`             uninstall a plugin (removes its bundle)
//! - `GET    /api/plugins/{id}/asset/{*p}`  serve a bundle asset (entry.js, …)

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::{AppError, AppState};

/// The identity/version block every plugin bundle's `manifest.json` carries.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginManifest {
    /// Stable plugin id — also the folder name under the plugin directory
    /// (validated with [`valid_plugin_id`] so it can never escape the store
    /// root).
    pub id: String,
    /// Human name shown in the editor's plugin manager.
    pub name: String,
    /// Bundle version string.
    pub version: String,
    /// One-line description for the manager catalog.
    #[serde(default)]
    pub description: String,
    /// The runtime entry asset (a relative path inside the bundle, e.g.
    /// `"entry.js"`) served by `GET /api/plugins/{id}/asset/{path}`.
    #[serde(default = "default_entry")]
    pub entry: String,
}

fn default_entry() -> String {
    "entry.js".to_string()
}

/// A plugin as the store reports it: its manifest plus enable/disable state.
#[derive(Debug, Clone, Serialize)]
pub struct PluginInstall {
    #[serde(flatten)]
    pub manifest: PluginManifest,
    /// `true` unless a `{id}.disabled` marker exists next to the bundle.
    pub enabled: bool,
}

/// The cloud plugin store: an on-disk catalog rooted at `{data_dir}/plugins`.
///
/// Each mutation takes the [`Mutex`] so two concurrent installs/uninstalls of
/// the same id serialise; reads ([`catalog`](PluginStore::catalog)) scan the
/// directory lock-free.
#[derive(Debug, Clone)]
pub struct PluginStore {
    lock: Arc<Mutex<()>>,
    plugin_dir: PathBuf,
}

/// Safe plugin-folder id: alphanumerics plus `-_.` — no path separators, no
/// leading dot (it becomes a folder name, so traversal must be impossible by
/// construction).
pub fn valid_plugin_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

impl PluginStore {
    /// Open the store rooted at `{data_dir}/plugins` (created on demand).
    pub fn new(data_dir: &Path) -> Self {
        Self {
            lock: Arc::new(Mutex::new(())),
            plugin_dir: data_dir.join("plugins"),
        }
    }

    /// Absolute path of the store root (exposed for tests/host tooling).
    pub fn root(&self) -> &Path {
        &self.plugin_dir
    }

    fn bundle_dir(&self, id: &str) -> PathBuf {
        self.plugin_dir.join(id)
    }

    fn manifest_path(&self, id: &str) -> PathBuf {
        self.bundle_dir(id).join("manifest.json")
    }

    fn disabled_marker(&self, id: &str) -> PathBuf {
        self.plugin_dir.join(format!("{id}.disabled"))
    }

    fn staging_dir(&self) -> PathBuf {
        self.plugin_dir
            .join(format!(".staging-{}", std::process::id()))
    }

    /// Every installed plugin, sorted by id, each with its enabled state.
    pub async fn catalog(&self) -> Result<Vec<PluginInstall>, AppError> {
        let mut out = Vec::new();
        if !self.plugin_dir.is_dir() {
            return Ok(out);
        }
        let mut entries = tokio::fs::read_dir(&self.plugin_dir)
            .await
            .map_err(|e| AppError::InternalError(format!("plugin_dir scan failed: {e}")))?;
        while let Some(en) = entries
            .next_entry()
            .await
            .map_err(|e| AppError::InternalError(format!("plugin_dir scan failed: {e}")))?
        {
            let fp = en.path();
            if !fp.is_dir() {
                continue;
            }
            let id = fp
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let manifest = match load_manifest(&fp).await {
                Ok(Some(m)) => m,
                _ => continue, // no manifest.json → not a plugin bundle
            };
            let enabled = !self.disabled_marker(&id).exists();
            out.push(PluginInstall { manifest, enabled });
        }
        out.sort_by(|a, b| a.manifest.id.cmp(&b.manifest.id));
        Ok(out)
    }

    /// Look up one installed plugin by id.
    pub async fn get(&self, id: &str) -> Result<Option<PluginInstall>, AppError> {
        if !valid_plugin_id(id) {
            return Ok(None);
        }
        let manifest = match load_manifest(&self.bundle_dir(id)).await {
            Ok(Some(m)) => m,
            _ => return Ok(None),
        };
        let enabled = !self.disabled_marker(id).exists();
        Ok(Some(PluginInstall { manifest, enabled }))
    }

    /// Install a plugin bundle from a raw zip archive.
    ///
    /// The archive must contain a `manifest.json` whose `id` passes
    /// [`valid_plugin_id`], and the id must not already be installed. The
    /// bundle is staged under `{plugin_dir}/.staging-*` first, and only
    /// renamed into `{plugin_dir}/{id}` once the manifest validated — so a
    /// malformed upload never corrupts the live catalog.
    pub async fn install_plugin(
        &self,
        id: &str,
        bundle: Bytes,
    ) -> Result<PluginManifest, AppError> {
        if !valid_plugin_id(id) {
            return Err(AppError::BadRequest(format!(
                "invalid plugin id `{id}` (alphanumerics plus -_. expected)"
            )));
        }
        let _guard = self.lock.lock().await;
        if self.manifest_path(id).is_file() {
            return Err(AppError::BadRequest(format!(
                "plugin `{id}` is already installed"
            )));
        }
        if bundle.is_empty() {
            return Err(AppError::BadRequest("empty plugin bundle".into()));
        }
        tokio::fs::create_dir_all(&self.plugin_dir)
            .await
            .map_err(|e| AppError::InternalError(format!("plugin_dir create failed: {e}")))?;

        // Parse the zip and buffer every entry into memory SYNCHRONOUSLY.
        // `zip::ZipFile`/`ZipArchive` are not `Send` (boxed `dyn Read`) and
        // must be dropped before any `.await` below, or the install handler's
        // future stops being `Send`.
        let staging = self.staging_dir();
        let _ = tokio::fs::remove_dir_all(&staging).await;
        tokio::fs::create_dir_all(&staging)
            .await
            .map_err(|e| AppError::InternalError(format!("staging create failed: {e}")))?;

        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        {
            let cursor = std::io::Cursor::new(bundle.to_vec());
            let mut archive = zip::ZipArchive::new(cursor)
                .map_err(|e| AppError::BadRequest(format!("not a valid plugin bundle zip: {e}")))?;
            for i in 0..archive.len() {
                let mut file = archive
                    .by_index(i)
                    .map_err(|e| AppError::BadRequest(format!("bundle read failed: {e}")))?;
                // zip 9 made entry names fallible: an undecodable raw name
                // fails the zip-slip guard here (bundle rejected) instead of
                // proceeding under a lossily-decoded path (zip 2 behavior).
                let name = file
                    .name()
                    .map_err(|e| {
                        AppError::BadRequest(format!("bundle entry name not decodable: {e}"))
                    })?
                    .into_owned();
                // Zip-slip guard: reject absolute paths / `..` escapes.
                let clean = Path::new(&name);
                if clean.is_absolute() || name.split('/').any(|seg| seg == "..") {
                    return Err(AppError::BadRequest(format!(
                        "bundle entry `{name}` escapes the plugin folder"
                    )));
                }
                if file.is_dir() {
                    continue;
                }
                let mut buf = Vec::with_capacity(file.size() as usize);
                file.read_to_end(&mut buf).map_err(|e| {
                    AppError::InternalError(format!("bundle entry read failed: {e}"))
                })?;
                files.push((name, buf));
                if files.last().is_some() && files.last().unwrap().0 == "manifest.json" {
                    let manifest: PluginManifest = serde_json::from_slice(&files.last().unwrap().1)
                        .map_err(|e| AppError::BadRequest(format!("invalid manifest.json: {e}")))?;
                    if manifest.id != id {
                        return Err(AppError::BadRequest(format!(
                            "manifest id `{}` does not match install id `{id}`",
                            manifest.id
                        )));
                    }
                    let entry_path = Path::new(&manifest.entry);
                    if manifest.entry.is_empty()
                        || entry_path.is_absolute()
                        || entry_path
                            .components()
                            .any(|c| matches!(c, std::path::Component::ParentDir))
                    {
                        return Err(AppError::BadRequest(format!(
                            "manifest entry `{}` is not a safe asset path",
                            manifest.entry
                        )));
                    }
                }
            }
        }

        // Every non-Send zip handle is dropped above; now write the staged
        // files with async IO (only `Send` values remain in the future).
        for (name, buf) in &files {
            let dest = staging.join(name);
            if let Some(parent) = dest.parent() {
                if !parent.as_os_str().is_empty() {
                    tokio::fs::create_dir_all(parent).await.map_err(|e| {
                        AppError::InternalError(format!("staging mkdir failed: {e}"))
                    })?;
                }
            }
            tokio::fs::write(&dest, buf)
                .await
                .map_err(|e| AppError::InternalError(format!("staging write failed: {e}")))?;
        }

        // Validate the manifest made it out of the archive, then promote.
        let manifest = match load_manifest(&staging).await {
            Ok(Some(m)) => m,
            _ => {
                let _ = tokio::fs::remove_dir_all(&staging).await;
                return Err(AppError::BadRequest(
                    "bundle has no valid manifest.json".into(),
                ));
            }
        };
        let dest = self.bundle_dir(&manifest.id);
        tokio::fs::rename(&staging, &dest)
            .await
            .map_err(|e| AppError::InternalError(format!("bundle promote failed: {e}")))?;
        tracing::info!(plugin = %manifest.id, version = %manifest.version, "plugin installed");
        Ok(manifest)
    }

    /// Enable an installed plugin (removes its `.disabled` marker). A plugin
    /// with no marker is already enabled — idempotent.
    pub async fn enable_plugin(&self, id: &str) -> Result<PluginManifest, AppError> {
        let _guard = self.lock.lock().await;
        let manifest = load_manifest(&self.bundle_dir(id))
            .await?
            .ok_or_else(|| AppError::NotFound(format!("plugin `{id}` is not installed")))?;
        let marker = self.disabled_marker(id);
        if marker.exists() {
            tokio::fs::remove_file(&marker)
                .await
                .map_err(|e| AppError::InternalError(format!("enable failed: {e}")))?;
        }
        Ok(manifest)
    }

    /// Disable an installed plugin (writes a `.disabled` marker). Idempotent.
    pub async fn disable_plugin(&self, id: &str) -> Result<PluginManifest, AppError> {
        let _guard = self.lock.lock().await;
        let manifest = load_manifest(&self.bundle_dir(id))
            .await?
            .ok_or_else(|| AppError::NotFound(format!("plugin `{id}` is not installed")))?;
        let marker = self.disabled_marker(id);
        if !marker.exists() {
            tokio::fs::write(&marker, b"disabled")
                .await
                .map_err(|e| AppError::InternalError(format!("disable failed: {e}")))?;
        }
        Ok(manifest)
    }

    /// Uninstall a plugin: remove its bundle folder and its `.disabled`
    /// marker. Unknown ids are 404.
    pub async fn uninstall(&self, id: &str) -> Result<(), AppError> {
        let _guard = self.lock.lock().await;
        let dir = self.bundle_dir(id);
        if !dir.is_dir() {
            return Err(AppError::NotFound(format!(
                "plugin `{id}` is not installed"
            )));
        }
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|e| AppError::InternalError(format!("uninstall failed: {e}")))?;
        let marker = self.disabled_marker(id);
        if marker.exists() {
            let _ = tokio::fs::remove_file(&marker).await;
        }
        Ok(())
    }

    /// Serve a stored bundle asset (e.g. `entry.js`) — path-traversal safe:
    /// the asset must resolve inside the plugin's own folder.
    pub async fn serve_bundle(&self, id: &str, asset: &str) -> Result<Vec<u8>, AppError> {
        let base = self.bundle_dir(id);
        if !valid_plugin_id(id) || !base.is_dir() {
            return Err(AppError::NotFound(format!(
                "plugin `{id}` is not installed"
            )));
        }
        let rel = Path::new(asset);
        if rel.is_absolute()
            || rel
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(AppError::BadRequest("unsafe bundle asset path".into()));
        }
        let path = base.join(rel);
        if !path.starts_with(&base) || !path.is_file() {
            return Err(AppError::NotFound(format!("asset `{asset}` not found")));
        }
        tokio::fs::read(&path)
            .await
            .map_err(|e| AppError::InternalError(format!("asset read failed: {e}")))
    }
}

async fn load_manifest(dir: &Path) -> Result<Option<PluginManifest>, AppError> {
    let path = dir.join("manifest.json");
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| AppError::InternalError(format!("manifest read failed: {e}")))?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|e| AppError::InternalError(format!("manifest parse failed: {e}")))
}

// ── HTTP handlers ────────────────────────────────────────────────────────

/// `GET /api/plugins` — the installed plugin catalog with enable state.
pub async fn list(State(state): State<AppState>) -> Result<Json<serde_json::Value>, AppError> {
    let catalog = state.plugins.catalog().await?;
    Ok(Json(serde_json::json!({
        "plugins": catalog,
        "count": catalog.len(),
    })))
}

/// `POST /api/plugins/install` — install a plugin bundle (raw zip body).
pub async fn install_bundle(
    State(state): State<AppState>,
    body: axum::body::Bytes,
) -> Result<Json<serde_json::Value>, AppError> {
    let manifest = crate::plugins::manifest_from_bundle(&body)?;
    let manifest = state.plugins.install_plugin(&manifest.id, body).await?;
    Ok(Json(serde_json::json!({ "ok": true, "plugin": manifest })))
}

/// `POST /api/plugins/{id}/enable` — enable an installed plugin.
pub async fn enable(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let manifest = state.plugins.enable_plugin(&id).await?;
    Ok(Json(serde_json::json!({ "ok": true, "plugin": manifest })))
}

/// `POST /api/plugins/{id}/disable` — disable an installed plugin.
pub async fn disable(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    let manifest = state.plugins.disable_plugin(&id).await?;
    Ok(Json(serde_json::json!({ "ok": true, "plugin": manifest })))
}

/// `DELETE /api/plugins/{id}` — uninstall a plugin (removes its bundle).
pub async fn uninstall(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, AppError> {
    state.plugins.uninstall(&id).await?;
    Ok(Json(serde_json::json!({ "ok": true })))
}

/// `GET /api/plugins/{id}/asset/{*path}` — serve a bundle asset as bytes.
pub async fn asset(
    State(state): State<AppState>,
    AxumPath((id, path)): AxumPath<(String, String)>,
) -> Result<Response, AppError> {
    let bytes = state.plugins.serve_bundle(&id, &path).await?;
    let content_type = if path.ends_with(".js") {
        "text/javascript"
    } else if path.ends_with(".json") {
        "application/json"
    } else {
        "application/octet-stream"
    };
    Ok(([(header::CONTENT_TYPE, content_type)], bytes).into_response())
}

/// Peek a bundle zip and return its manifest (used by `install` to learn the
/// id before staging). Shared with the editor's static catalog merge.
pub fn manifest_from_bundle(bundle: &Bytes) -> Result<PluginManifest, AppError> {
    let cursor = std::io::Cursor::new(bundle.to_vec());
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| AppError::BadRequest(format!("not a valid plugin bundle zip: {e}")))?;
    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| AppError::BadRequest(format!("bundle read failed: {e}")))?;
        if !file.name().is_ok_and(|n| n == "manifest.json") {
            continue;
        }
        let mut buf = Vec::with_capacity(file.size() as usize);
        file.read_to_end(&mut buf)
            .map_err(|e| AppError::InternalError(format!("manifest read failed: {e}")))?;
        return serde_json::from_slice(&buf)
            .map_err(|e| AppError::BadRequest(format!("invalid manifest.json: {e}")));
    }
    Err(AppError::BadRequest("bundle has no manifest.json".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn require_send<F: std::future::Future + Send>(f: F) {
        // Compile-time Send probe only — the future is never polled or awaited.
        std::mem::drop(f);
    }

    #[test]
    fn install_plugin_future_is_send() {
        let store = PluginStore::new(std::path::Path::new("/tmp/wo-sendprobe"));
        require_send(store.install_plugin("a", axum::body::Bytes::new()));
    }
    use std::io::Write;

    fn temp_data_dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "wo-plugin-store-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn make_bundle(id: &str) -> Bytes {
        let mut bytes = Vec::new();
        {
            let mut zw = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
            let opts = zip::write::SimpleFileOptions::default();
            let manifest = serde_json::json!({
                "id": id,
                "name": format!("Plugin {id}"),
                "version": "1.0.0",
                "description": "test bundle",
                "entry": "entry.js",
            });
            zw.start_file("manifest.json", opts).unwrap();
            zw.write_all(manifest.to_string().as_bytes()).unwrap();
            zw.start_file("entry.js", opts).unwrap();
            zw.write_all(b"export default {};\n").unwrap();
        }
        Bytes::from(bytes)
    }

    #[tokio::test]
    async fn install_enable_disable_uninstall_lifecycle() {
        let dir = temp_data_dir("lifecycle");
        let store = PluginStore::new(&dir);
        let bundle = make_bundle("demo");
        let manifest = store.install_plugin("demo", bundle).await.unwrap();
        assert_eq!(manifest.id, "demo");
        assert_eq!(manifest.entry, "entry.js");

        let catalog = store.catalog().await.unwrap();
        assert_eq!(catalog.len(), 1);
        assert!(catalog[0].enabled, "fresh install is enabled");

        let m = store.disable_plugin("demo").await.unwrap();
        assert_eq!(m.id, "demo");
        assert!(!store.get("demo").await.unwrap().unwrap().enabled);
        // idempotent
        store.disable_plugin("demo").await.unwrap();
        assert!(!store.catalog().await.unwrap()[0].enabled);

        store.enable_plugin("demo").await.unwrap();
        assert!(store.get("demo").await.unwrap().unwrap().enabled);
        // idempotent
        store.enable_plugin("demo").await.unwrap();

        let asset = store.serve_bundle("demo", "entry.js").await.unwrap();
        assert_eq!(asset, b"export default {};\n");

        store.uninstall("demo").await.unwrap();
        assert!(store.catalog().await.unwrap().is_empty());
        assert!(store.get("demo").await.unwrap().is_none());
        let err = store.serve_bundle("demo", "entry.js").await.unwrap_err();
        assert!(matches!(err, AppError::NotFound(_)));
    }

    #[tokio::test]
    async fn install_rejects_wrong_id_and_duplicate() {
        let dir = temp_data_dir("reject");
        let store = PluginStore::new(&dir);
        let err = store
            .install_plugin("other", make_bundle("demo"))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::BadRequest(_)), "{err}");
        assert!(store.catalog().await.unwrap().is_empty());

        store
            .install_plugin("demo", make_bundle("demo"))
            .await
            .unwrap();
        let err = store
            .install_plugin("demo", make_bundle("demo"))
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::BadRequest(_)), "{err}");
    }

    #[test]
    fn valid_plugin_id_blocks_traversal() {
        assert!(valid_plugin_id("acme-widget"));
        assert!(valid_plugin_id("photoeditor.v2"));
        assert!(!valid_plugin_id(""));
        assert!(!valid_plugin_id(".."));
        assert!(!valid_plugin_id("../esc"));
        assert!(!valid_plugin_id("a/b"));
        assert!(!valid_plugin_id(".hidden"));
        assert!(!valid_plugin_id("a b"));
    }
}
