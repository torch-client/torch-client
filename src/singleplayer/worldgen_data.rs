#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::{Component, PathBuf};

#[cfg(target_arch = "wasm32")]
use crate::platform::assets;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::storage;

struct Set {
    name: &'static str,
    base: &'static str,
    dirs: &'static [&'static str],
}

const WORLDGEN: Set = Set {
    name: "worldgen",
    base: "worldgen",
    dirs: &[
        "worldgen/density_function",
        "worldgen/material_condition",
        "worldgen/material_rule",
        "worldgen/noise",
        "worldgen/noise_settings",
    ],
};

const STRUCTURE: Set = Set {
    name: "structure",
    base: "structure",
    dirs: &["structure"],
};

const SETS: [&Set; 2] = [&WORLDGEN, &STRUCTURE];

#[cfg(not(target_arch = "wasm32"))]
const SINGLEPLAYER_VERSION: &str = "26.3";

#[cfg(not(target_arch = "wasm32"))]
const VERSION_MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

#[cfg(not(target_arch = "wasm32"))]
const DATA_KEY: &str = "data/minecraft/";

pub(crate) enum Error {
    Missing(&'static str),
    Io(String),
}

pub(crate) struct Folders {
    pub(crate) worldgen: PathBuf,
    pub(crate) structure: PathBuf,
    #[cfg(target_arch = "wasm32")]
    pub(crate) packed: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ensure() -> Result<Folders, Error> {
    let missing: Vec<&Set> = SETS
        .iter()
        .copied()
        .filter(|&set| !extracted(set))
        .collect();
    if !missing.is_empty() {
        let jar = client_jar()?;
        for set in missing {
            extract_set(set, &jar)?;
        }
    }
    Ok(Folders {
        worldgen: target(&WORLDGEN),
        structure: target(&STRUCTURE),
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn ensure() -> Result<Folders, Error> {
    Ok(Folders {
        worldgen: PathBuf::from("/data").join(WORLDGEN.name),
        structure: PathBuf::from("/data").join(STRUCTURE.name),
        packed: packed()?,
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn packed() -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    for set in SETS {
        let files = collect(set)?;
        for (relative, bytes) in &files {
            let parts: Vec<&str> = relative
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect();
            let path = format!("{}/{}", set.name, parts.join("/"));
            for field in [path.as_bytes(), bytes.as_slice()] {
                let len = u32::try_from(field.len())
                    .map_err(|_| Error::Io(format!("{path} is too large to pack")))?;
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(field);
            }
        }
        crate::log_info!("worlds", "packed {} {} files", files.len(), set.name);
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn available() -> bool {
    SETS.iter().all(|set| extracted(set))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn available() -> bool {
    let data = crate::datapack_root();
    SETS.iter().all(|set| {
        set.dirs
            .iter()
            .all(|dir| !assets::walk(data.join(dir)).is_empty())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn extracted(set: &Set) -> bool {
    let target = target(set);
    set.dirs.iter().all(|dir| {
        let inner = dir
            .strip_prefix(set.base)
            .unwrap_or(dir)
            .trim_start_matches('/');
        target.join(inner).is_dir()
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn remove_incomplete(set: &Set) -> Result<(), String> {
    let target = target(set);
    match std::fs::remove_dir_all(&target) {
        Ok(()) => {
            crate::log_info!("worlds", "removed incomplete {}", target.display());
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("{}: {e}", target.display())),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn install(_entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    ensure().map_err(|e| match e {
        Error::Missing(dir) => {
            format!("the {SINGLEPLAYER_VERSION} client jar has no data/minecraft/{dir}")
        }
        Error::Io(detail) => detail,
    })?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear() -> Result<(), String> {
    let mut first_failure = None;
    for set in SETS {
        let root = root(set);
        match std::fs::remove_dir_all(&root) {
            Ok(()) => crate::log_info!("worlds", "deleted {}", root.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                first_failure.get_or_insert_with(|| format!("{}: {e}", root.display()));
            }
        }
    }
    let jar = jar_cache();
    match std::fs::remove_file(&jar) {
        Ok(()) => crate::log_info!("worlds", "deleted {}", jar.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => {
            first_failure.get_or_insert_with(|| format!("{}: {e}", jar.display()));
        }
    }
    first_failure.map_or(Ok(()), Err)
}

#[cfg(not(target_arch = "wasm32"))]
fn root(set: &Set) -> PathBuf {
    let root = storage::dir().join("singleplayer").join(set.name);
    std::path::absolute(&root).unwrap_or(root)
}

#[cfg(not(target_arch = "wasm32"))]
fn target(set: &Set) -> PathBuf {
    root(set).join(SINGLEPLAYER_VERSION)
}

#[cfg(not(target_arch = "wasm32"))]
fn jar_cache() -> PathBuf {
    let root = storage::dir().join("singleplayer");
    let root = std::path::absolute(&root).unwrap_or(root);
    root.join(format!("minecraft-{SINGLEPLAYER_VERSION}.jar"))
}

#[cfg(not(target_arch = "wasm32"))]
fn extract_set(set: &Set, jar: &[u8]) -> Result<(), Error> {
    let files = files_from_jar(set, jar)?;
    remove_incomplete(set).map_err(Error::Io)?;
    write_set(set, &files).map_err(Error::Io)?;
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn files_from_jar(set: &Set, jar: &[u8]) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let entries = crate::util::zip::entries(jar).map_err(|e| {
        Error::Io(format!(
            "the {SINGLEPLAYER_VERSION} client jar is not readable: {e}"
        ))
    })?;
    let base = format!("{DATA_KEY}{}/", set.base);
    let mut out = Vec::new();
    for &dir in set.dirs {
        let prefix = format!("{DATA_KEY}{dir}/");
        let before = out.len();
        for entry in &entries {
            if entry.name.ends_with('/') || !entry.name.starts_with(&prefix) {
                continue;
            }
            let relative = entry
                .name
                .strip_prefix(&base)
                .map(Path::new)
                .filter(|r| r.components().all(|c| matches!(c, Component::Normal(_))))
                .ok_or_else(|| Error::Io(format!("unexpected jar entry {}", entry.name)))?;
            let bytes = crate::util::zip::read(jar, entry).map_err(|e| {
                Error::Io(format!(
                    "could not read {} in the {SINGLEPLAYER_VERSION} client jar: {e}",
                    entry.name
                ))
            })?;
            out.push((relative.to_path_buf(), bytes));
        }
        if out.len() == before {
            return Err(Error::Missing(dir));
        }
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn client_jar() -> Result<Vec<u8>, Error> {
    let (url, sha1, size) = client_jar_info()?;
    let cache = jar_cache();
    if let Ok(bytes) = std::fs::read(&cache) {
        if sha1.is_empty() || crate::util::hash::sha1_hex(&bytes) == sha1 {
            crate::log_info!(
                "worlds",
                "reusing the cached {} client jar at {} ({} bytes)",
                SINGLEPLAYER_VERSION,
                cache.display(),
                bytes.len()
            );
            return Ok(bytes);
        }
        crate::log_warn!(
            "worlds",
            "the cached {} client jar at {} does not match its published sha1; \
             downloading it again",
            SINGLEPLAYER_VERSION,
            cache.display()
        );
    }
    if size > 0 {
        crate::log_info!(
            "worlds",
            "downloading the {} client jar ({size} bytes) from {url}",
            SINGLEPLAYER_VERSION
        );
    } else {
        crate::log_info!(
            "worlds",
            "downloading the {} client jar from {url}",
            SINGLEPLAYER_VERSION
        );
    }
    let bytes = fetch_blocking(&url)?;
    if !sha1.is_empty() {
        let got = crate::util::hash::sha1_hex(&bytes);
        if got != sha1 {
            return Err(Error::Io(format!(
                "the {SINGLEPLAYER_VERSION} client jar from {url} hashed to {got}, \
                 expected {sha1}"
            )));
        }
    }
    store_jar_cache(&cache, &bytes);
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
fn client_jar_info() -> Result<(String, String, u64), Error> {
    let manifest_bytes = fetch_blocking(VERSION_MANIFEST)?;
    let manifest: serde_json::Value = serde_json::from_slice(&manifest_bytes)
        .map_err(|e| Error::Io(format!("the version manifest is not readable: {e}")))?;
    let meta_url = manifest["versions"]
        .as_array()
        .and_then(|versions| {
            versions
                .iter()
                .find(|v| v["id"].as_str() == Some(SINGLEPLAYER_VERSION))
        })
        .and_then(|v| v["url"].as_str())
        .ok_or_else(|| {
            Error::Io(format!(
                "the version manifest lists no {SINGLEPLAYER_VERSION}"
            ))
        })?
        .to_owned();
    let meta_bytes = fetch_blocking(&meta_url)?;
    let meta: serde_json::Value = serde_json::from_slice(&meta_bytes).map_err(|e| {
        Error::Io(format!(
            "the {SINGLEPLAYER_VERSION} version metadata is not readable: {e}"
        ))
    })?;
    let client = &meta["downloads"]["client"];
    let url = client["url"].as_str().ok_or_else(|| {
        Error::Io(format!(
            "the {SINGLEPLAYER_VERSION} metadata names no client download"
        ))
    })?;
    let sha1 = client["sha1"].as_str().unwrap_or("");
    let size = client["size"].as_u64().unwrap_or(0);
    Ok((url.to_owned(), sha1.to_owned(), size))
}

#[cfg(not(target_arch = "wasm32"))]
fn store_jar_cache(cache: &Path, bytes: &[u8]) {
    let mut part_os = cache.as_os_str().to_owned();
    part_os.push(".part");
    let part = PathBuf::from(part_os);
    let stored = (|| -> std::io::Result<()> {
        if let Some(parent) = cache.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, cache)
    })();
    if let Err(e) = stored {
        let _ = std::fs::remove_file(&part);
        crate::log_warn!(
            "worlds",
            "could not cache the client jar at {}: {e}",
            cache.display()
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_blocking(url: &str) -> Result<Vec<u8>, Error> {
    let shown = url.to_owned();
    let url = url.to_owned();
    match std::thread::Builder::new()
        .name("worldgen-data".into())
        .spawn(move || get_blocking(&url))
    {
        Ok(handle) => handle
            .join()
            .map_err(|_| Error::Io(format!("downloading {shown} panicked")))?,
        Err(e) => Err(Error::Io(format!(
            "could not start the download thread for {shown}: {e}"
        ))),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn get_blocking(url: &str) -> Result<Vec<u8>, Error> {
    let resp = http_client()?
        .get(url)
        .send()
        .map_err(|e| Error::Io(format!("could not download {url}: {e}")))?
        .error_for_status()
        .map_err(|e| Error::Io(format!("could not download {url}: {e}")))?;
    resp.bytes()
        .map(|b| b.to_vec())
        .map_err(|e| Error::Io(format!("could not download {url}: {e}")))
}

#[cfg(not(target_arch = "wasm32"))]
fn http_client() -> Result<&'static reqwest::blocking::Client, Error> {
    static CLIENT: std::sync::OnceLock<Result<reqwest::blocking::Client, String>> =
        std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            crate::install_crypto_provider();
            let builder =
                reqwest::blocking::Client::builder().user_agent(crate::platform::http::USER_AGENT);
            #[cfg(target_os = "android")]
            let builder = match crate::android_tls_config() {
                Some(tls) => builder.tls_backend_preconfigured(tls),
                None => builder,
            };
            builder.build().map_err(|e| e.to_string())
        })
        .as_ref()
        .map_err(|e| Error::Io(format!("could not create the HTTP client: {e}")))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_set(set: &Set, files: &[(PathBuf, Vec<u8>)]) -> Result<PathBuf, String> {
    let root = root(set);
    let target = root.join(SINGLEPLAYER_VERSION);
    let stale_prefix = format!("{SINGLEPLAYER_VERSION}.tmp-");
    for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&stale_prefix))
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let staged = root.join(format!("{SINGLEPLAYER_VERSION}.tmp-{}", std::process::id()));
    let written = write_all(&staged, files).and_then(|()| std::fs::rename(&staged, &target));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&staged);
        if target.is_dir() {
            return Ok(target);
        }
        return Err(format!("{}: {e}", target.display()));
    }
    crate::log_info!(
        "worlds",
        "extracted {} {} files to {}",
        files.len(),
        set.name,
        target.display()
    );
    Ok(target)
}

#[cfg(target_arch = "wasm32")]
fn collect(set: &Set) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let data = crate::datapack_root();
    let base = data.join(set.base);
    let mut out = Vec::new();
    for &dir in set.dirs {
        let paths = assets::walk(data.join(dir));
        if paths.is_empty() {
            return Err(Error::Missing(dir));
        }
        for path in paths {
            let relative = path
                .strip_prefix(&base)
                .ok()
                .filter(|r| r.components().all(|c| matches!(c, Component::Normal(_))))
                .ok_or_else(|| Error::Io(format!("unexpected asset path {}", path.display())))?;
            let bytes = assets::read(&path)
                .ok_or_else(|| Error::Io(format!("could not read {}", path.display())))?;
            out.push((relative.to_path_buf(), bytes.into_owned()));
        }
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_all(dir: &Path, files: &[(PathBuf, Vec<u8>)]) -> std::io::Result<()> {
    for (relative, bytes) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
    }
    Ok(())
}
