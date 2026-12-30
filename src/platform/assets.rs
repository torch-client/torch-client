use std::borrow::Cow;
use std::path::{Path, PathBuf};

pub(crate) fn read(path: impl AsRef<Path>) -> Option<Cow<'static, [u8]>> {
    let path = path.as_ref();
    #[cfg(resource_packs)]
    if let Some(bytes) = pack_key(path).and_then(|key| archive::pack_get(&key)) {
        return Some(Cow::Owned(bytes));
    }
    read_base(path)
}

pub(crate) fn read_base(path: &Path) -> Option<Cow<'static, [u8]>> {
    if let Some(key) = archive_key(path) {
        return archive::get(&key).map(Cow::Borrowed);
    }
    #[cfg(packed_assets)]
    {
        None
    }
    #[cfg(not(packed_assets))]
    {
        if !inside_assets(path) {
            return None;
        }
        std::fs::read(path).ok().map(Cow::Owned)
    }
}

pub(crate) fn read_to_string(path: impl AsRef<Path>) -> Option<Cow<'static, str>> {
    utf8(read(path)?)
}

pub(crate) fn read_to_string_base(path: impl AsRef<Path>) -> Option<Cow<'static, str>> {
    utf8(read_base(path.as_ref())?)
}

#[cfg_attr(not(resource_packs), allow(unused_variables))]
pub(crate) fn read_namespaced(namespace: &str, relative: &str) -> Option<Vec<u8>> {
    #[cfg(resource_packs)]
    {
        archive::packs_active()
            .then(|| archive::pack_get(&format!("assets/{namespace}/{relative}")))?
    }
    #[cfg(not(resource_packs))]
    None
}

pub(crate) fn read_namespaced_to_string(
    namespace: &str,
    relative: &str,
) -> Option<Cow<'static, str>> {
    utf8(Cow::Owned(read_namespaced(namespace, relative)?))
}

#[cfg_attr(not(resource_packs), allow(unused_variables))]
pub(crate) fn read_namespaced_stack(namespace: &str, relative: &str) -> Vec<Cow<'static, str>> {
    #[cfg(resource_packs)]
    {
        let copies = archive::pack_stack(&format!("assets/{namespace}/{relative}"));
        copies
            .into_iter()
            .filter_map(|b| utf8(Cow::Owned(b)))
            .collect()
    }
    #[cfg(not(resource_packs))]
    Vec::new()
}

#[cfg_attr(not(resource_packs), allow(unused_variables))]
pub(crate) fn walk_namespaced(folder: &str) -> Vec<(String, String)> {
    #[cfg(resource_packs)]
    {
        archive::pack_foreign_files(folder).into_iter().collect()
    }
    #[cfg(not(resource_packs))]
    Vec::new()
}

#[cfg_attr(not(resource_packs), allow(unused_variables))]
pub(crate) fn read_namespaced_metadata(namespace: &str, png: &str) -> Option<Vec<u8>> {
    #[cfg(resource_packs)]
    {
        let key = format!("assets/{namespace}/{png}");
        archive::pack_metadata(&key, &format!("{key}.mcmeta")).flatten()
    }
    #[cfg(not(resource_packs))]
    None
}

pub(crate) fn pack_item_ids() -> Vec<String> {
    #[cfg(resource_packs)]
    {
        archive::pack_item_ids().into_iter().collect()
    }
    #[cfg(not(resource_packs))]
    Vec::new()
}

fn utf8(bytes: Cow<'static, [u8]>) -> Option<Cow<'static, str>> {
    match bytes {
        Cow::Borrowed(b) => std::str::from_utf8(skip_bom(b)).ok().map(Cow::Borrowed),
        Cow::Owned(mut v) => {
            v.drain(..v.len() - skip_bom(&v).len());
            String::from_utf8(v).ok().map(Cow::Owned)
        }
    }
}

pub(crate) fn skip_bom(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)
}

pub(crate) fn read_stack(path: impl AsRef<Path>) -> Vec<Cow<'static, str>> {
    let path = path.as_ref();
    #[cfg_attr(not(resource_packs), allow(unused_mut))]
    let mut out: Vec<Cow<'static, str>> = read_base(path).and_then(utf8).into_iter().collect();
    #[cfg(resource_packs)]
    if let Some(key) = pack_key(path) {
        out.extend(
            archive::pack_stack(&key)
                .into_iter()
                .filter_map(|b| utf8(Cow::Owned(b))),
        );
    }
    out
}

pub(crate) fn read_metadata(png: impl AsRef<Path>) -> Option<Cow<'static, [u8]>> {
    let png = png.as_ref();
    #[cfg(resource_packs)]
    if let Some(key) = pack_key(png)
        && let Some(found) = archive::pack_metadata(&key, &format!("{key}.mcmeta"))
    {
        return found.map(Cow::Owned);
    }
    read_base(&png.with_extension("png.mcmeta"))
}

#[cfg(cem)]
pub(crate) fn exists(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    pack_key(path).is_some_and(|key| archive::pack_has(&key)) || exists_base(path)
}

#[cfg_attr(not(resource_packs), allow(unused_variables))]
pub(crate) fn added_by_pack(path: &Path) -> bool {
    #[cfg(resource_packs)]
    {
        archive::packs_active() && !exists_base(path)
    }
    #[cfg(not(resource_packs))]
    false
}

#[cfg(resource_packs)]
fn exists_base(path: &Path) -> bool {
    if let Some(key) = archive_key(path) {
        return archive::get(&key).is_some();
    }
    #[cfg(packed_assets)]
    {
        false
    }
    #[cfg(not(packed_assets))]
    {
        inside_assets(path) && path.is_file()
    }
}

#[cfg(cem)]
pub(crate) fn read_pack_ranked(path: impl AsRef<Path>) -> Option<(usize, Vec<u8>)> {
    archive::pack_rank_get(&pack_key(path.as_ref())?)
}

pub(crate) fn read_dir(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    let dir = dir.as_ref();
    #[cfg_attr(not(resource_packs), allow(unused_mut))]
    let mut out = read_dir_base(dir);
    #[cfg(resource_packs)]
    add_pack_files(dir, &mut out, false);
    out
}

fn read_dir_base(dir: &Path) -> Vec<PathBuf> {
    if let Some(prefix) = archive_key(dir) {
        return archive::children(&prefix)
            .map(|name| dir.join(name))
            .collect();
    }
    #[cfg(packed_assets)]
    {
        Vec::new()
    }
    #[cfg(not(packed_assets))]
    {
        if !inside_assets(dir) {
            return Vec::new();
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .map(|e| e.path())
            .collect()
    }
}

pub(crate) fn open_image(path: impl AsRef<Path>) -> Result<image::DynamicImage, image::ImageError> {
    let path = path.as_ref();
    let bytes = read(path).ok_or_else(|| {
        image::ImageError::IoError(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} is not in the assets", path.display()),
        ))
    })?;
    image::load_from_memory(&bytes)
}

pub(crate) fn open_gui_image(
    path: impl AsRef<Path>,
) -> Result<image::RgbaImage, image::ImageError> {
    let path = path.as_ref();
    #[cfg_attr(not(resource_packs), allow(unused_mut))]
    let mut img = open_image(path)?.to_rgba8();
    #[cfg(resource_packs)]
    if let Some((w, h)) = read_base(path).and_then(|bytes| {
        image::ImageReader::new(std::io::Cursor::new(bytes))
            .with_guessed_format()
            .ok()?
            .into_dimensions()
            .ok()
    }) && (img.width() > w || img.height() > h)
    {
        img = image::imageops::resize(&img, w, h, image::imageops::FilterType::Nearest);
    }
    Ok(img)
}

pub(crate) fn walk(dir: impl AsRef<Path>) -> Vec<PathBuf> {
    let dir = dir.as_ref();
    #[cfg_attr(not(resource_packs), allow(unused_mut))]
    let mut out = walk_base(dir);
    #[cfg(resource_packs)]
    add_pack_files(dir, &mut out, true);
    out
}

fn walk_base(dir: &Path) -> Vec<PathBuf> {
    if let Some(prefix) = archive_key(dir) {
        return archive::descendants(&prefix)
            .map(|rest| dir.join(rest))
            .collect();
    }
    #[cfg(packed_assets)]
    {
        Vec::new()
    }
    #[cfg(not(packed_assets))]
    {
        let mut out = Vec::new();
        if !inside_assets(dir) {
            return out;
        }
        let mut stack = vec![dir.to_path_buf()];
        while let Some(next) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&next) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                match entry.file_type() {
                    Ok(t) if t.is_dir() => stack.push(path),
                    Ok(t) if t.is_file() => out.push(path),
                    _ => {}
                }
            }
        }
        out
    }
}

#[cfg(resource_packs)]
fn pack_key(path: &Path) -> Option<String> {
    if !archive::packs_active() {
        return None;
    }
    key(path)
}

#[cfg(resource_packs)]
fn add_pack_files(dir: &Path, out: &mut Vec<PathBuf>, deep: bool) {
    let Some(prefix) = pack_key(dir) else { return };
    let mut listed: std::collections::HashSet<PathBuf> = out.iter().cloned().collect();
    for path in archive::pack_files(&prefix, deep)
        .into_iter()
        .map(|name| dir.join(name))
    {
        if inside_assets(&path) && listed.insert(path.clone()) {
            out.push(path);
        }
    }
}

#[cfg(any(not(packed_assets), resource_packs))]
fn inside_assets(path: &Path) -> bool {
    let under = |root: &Path| {
        path.strip_prefix(root).is_ok_and(|rest| {
            rest.components()
                .all(|part| matches!(part, std::path::Component::Normal(_)))
        })
    };
    let inside = under(crate::assets_root())
        || under(crate::datapack_root())
        || under(&crate::textures_dir());
    if !inside {
        crate::log_warn_once!("assets", "refused a path outside the assets folders");
    }
    inside
}

fn archive_key(path: &Path) -> Option<String> {
    if !archive::active() {
        return None;
    }
    key(path)
}

fn key(path: &Path) -> Option<String> {
    let slashes = |p: &Path| p.to_string_lossy().replace('\\', "/");
    if let Ok(relative) = path.strip_prefix(crate::assets_root()) {
        return Some(format!("assets/minecraft/{}", slashes(relative)));
    }
    let relative = path.strip_prefix(crate::datapack_root()).ok()?;
    Some(format!("data/minecraft/{}", slashes(relative)))
}

pub(crate) mod archive {
    use std::collections::{BTreeSet, HashMap};
    use std::sync::OnceLock;
    #[cfg(resource_packs)]
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    pub(crate) type Layer = HashMap<String, &'static [u8]>;

    static BASE: OnceLock<Vec<Layer>> = OnceLock::new();

    #[cfg(resource_packs)]
    pub(crate) struct OwnedLayer {
        pub(crate) bytes: Box<[u8]>,
        pub(crate) files: HashMap<String, std::ops::Range<usize>>,
    }

    #[cfg(resource_packs)]
    impl OwnedLayer {
        pub(crate) fn get(&self, key: &str) -> Option<&[u8]> {
            self.files.get(key).map(|range| &self.bytes[range.clone()])
        }
    }

    #[cfg(resource_packs)]
    struct Mounted {
        server: Vec<Arc<OwnedLayer>>,
        selected: Vec<Arc<OwnedLayer>>,
    }

    #[cfg(resource_packs)]
    impl Mounted {
        fn layers(&self) -> impl DoubleEndedIterator<Item = &OwnedLayer> {
            self.server
                .iter()
                .chain(&self.selected)
                .map(|layer| &**layer)
        }
    }

    #[cfg(resource_packs)]
    static MOUNTED: parking_lot::RwLock<Mounted> = parking_lot::RwLock::new(Mounted {
        server: Vec::new(),
        selected: Vec::new(),
    });

    #[cfg(resource_packs)]
    static ANY: AtomicBool = AtomicBool::new(false);

    #[cfg(resource_packs)]
    fn mount(change: impl FnOnce(&mut Mounted)) {
        let mut mounted = MOUNTED.write();
        change(&mut mounted);
        ANY.store(
            !mounted.server.is_empty() || !mounted.selected.is_empty(),
            Ordering::Relaxed,
        );
    }

    #[cfg(resource_packs)]
    pub(crate) fn set_selected(layers: Vec<Arc<OwnedLayer>>) {
        mount(|m| m.selected = layers);
    }

    #[cfg(resource_packs)]
    pub(crate) fn set_server(layers: Vec<Arc<OwnedLayer>>) {
        mount(|m| m.server = layers);
    }

    #[cfg(resource_packs)]
    pub(crate) fn selected() -> Vec<Arc<OwnedLayer>> {
        MOUNTED.read().selected.clone()
    }

    #[cfg(all(resource_packs, target_arch = "wasm32"))]
    pub(crate) fn mounted() -> Vec<Arc<OwnedLayer>> {
        let mounted = MOUNTED.read();
        mounted
            .server
            .iter()
            .chain(&mounted.selected)
            .cloned()
            .collect()
    }

    #[cfg(resource_packs)]
    pub(crate) fn packs_active() -> bool {
        ANY.load(Ordering::Relaxed)
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_get(key: &str) -> Option<Vec<u8>> {
        MOUNTED
            .read()
            .layers()
            .find_map(|layer| layer.get(key))
            .map(<[u8]>::to_vec)
    }

    #[cfg(cem)]
    pub(crate) fn pack_rank_get(key: &str) -> Option<(usize, Vec<u8>)> {
        MOUNTED
            .read()
            .layers()
            .enumerate()
            .find_map(|(rank, layer)| layer.get(key).map(|bytes| (rank, bytes.to_vec())))
    }

    #[cfg(all(resource_packs, any(feature = "audio", cem)))]
    pub(crate) fn pack_has(key: &str) -> bool {
        MOUNTED
            .read()
            .layers()
            .any(|layer| layer.files.contains_key(key))
    }

    #[cfg(all(resource_packs, feature = "audio"))]
    pub(crate) fn pack_sound_namespaces() -> BTreeSet<String> {
        MOUNTED
            .read()
            .layers()
            .flat_map(|layer| layer.files.keys())
            .filter_map(|key| key.strip_prefix("assets/")?.strip_suffix("/sounds.json"))
            .filter(|namespace| !namespace.contains('/'))
            .map(str::to_owned)
            .collect()
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_item_ids() -> BTreeSet<String> {
        MOUNTED
            .read()
            .layers()
            .flat_map(|layer| layer.files.keys())
            .filter_map(|key| item_id(key))
            .collect()
    }

    #[cfg(resource_packs)]
    fn item_id(key: &str) -> Option<String> {
        let (namespace, rest) = key.strip_prefix("assets/")?.split_once('/')?;
        let path = rest.strip_prefix("items/")?.strip_suffix(".json")?;
        Some(if namespace == "minecraft" {
            path.to_owned()
        } else {
            format!("{namespace}:{path}")
        })
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_foreign_files(folder: &str) -> BTreeSet<(String, String)> {
        MOUNTED
            .read()
            .layers()
            .flat_map(|layer| layer.files.keys())
            .filter_map(|key| foreign_file(key, folder))
            .map(|(namespace, path)| (namespace.to_owned(), path.to_owned()))
            .collect()
    }

    #[cfg(resource_packs)]
    pub(crate) fn foreign_file<'a>(key: &'a str, folder: &str) -> Option<(&'a str, &'a str)> {
        let (namespace, path) = key.strip_prefix("assets/")?.split_once('/')?;
        (namespace != "minecraft" && path.strip_prefix(folder)?.starts_with('/'))
            .then_some((namespace, path))
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_stack(key: &str) -> Vec<Vec<u8>> {
        MOUNTED
            .read()
            .layers()
            .rev()
            .filter_map(|layer| layer.get(key))
            .map(<[u8]>::to_vec)
            .collect()
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_metadata(png: &str, meta: &str) -> Option<Option<Vec<u8>>> {
        walk_metadata(MOUNTED.read().layers(), png, meta)
    }

    #[cfg(resource_packs)]
    fn walk_metadata<'a>(
        layers: impl Iterator<Item = &'a OwnedLayer>,
        png: &str,
        meta: &str,
    ) -> Option<Option<Vec<u8>>> {
        for layer in layers {
            if let Some(bytes) = layer.get(meta) {
                return Some(Some(bytes.to_vec()));
            }
            if layer.get(png).is_some() {
                return Some(None);
            }
        }
        None
    }

    #[cfg(resource_packs)]
    pub(crate) fn pack_files(prefix: &str, deep: bool) -> Vec<String> {
        let prefix = format!("{}/", prefix.trim_end_matches('/'));
        MOUNTED
            .read()
            .layers()
            .flat_map(|layer| layer.files.keys())
            .filter_map(|key| key.strip_prefix(&prefix))
            .filter(|rest| deep || !rest.contains('/'))
            .map(str::to_owned)
            .collect()
    }

    #[cfg_attr(not(packed_assets), allow(dead_code))]
    pub(crate) fn load(packed: Vec<u8>) -> Result<(), String> {
        install(vec![super::unpack(packed)?])
    }

    #[cfg_attr(
        all(not(packed_assets), not(feature = "asset_download")),
        allow(dead_code)
    )]
    pub(crate) fn install(layers: Vec<Layer>) -> Result<(), String> {
        BASE.set(layers)
            .map_err(|_| "assets already loaded".to_owned())
    }

    pub(crate) fn active() -> bool {
        BASE.get().is_some_and(|l| !l.is_empty())
    }

    pub(crate) fn get(key: &str) -> Option<&'static [u8]> {
        BASE.get()?.iter().find_map(|layer| layer.get(key)).copied()
    }

    pub(crate) fn children(prefix: &str) -> impl Iterator<Item = &'static str> {
        descendants(prefix).filter(|rest| !rest.contains('/'))
    }

    pub(crate) fn descendants(prefix: &str) -> impl Iterator<Item = &'static str> {
        let prefix = format!("{}/", prefix.trim_end_matches('/'));
        BASE.get()
            .into_iter()
            .flatten()
            .flat_map(|files| files.keys())
            .filter_map(|k| k.strip_prefix(&prefix))
            .collect::<BTreeSet<_>>()
            .into_iter()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn entries() -> Vec<(&'static str, &'static [u8])> {
        let mut seen = std::collections::HashSet::new();
        BASE.get()
            .into_iter()
            .flatten()
            .flat_map(|layer| layer.iter())
            .filter(|(key, _)| seen.insert(key.as_str()))
            .map(|(key, bytes)| (key.as_str(), *bytes))
            .collect()
    }

    #[cfg(all(test, resource_packs))]
    mod tests {
        use super::*;

        fn layer(body: &[u8]) -> Arc<OwnedLayer> {
            let files = HashMap::from([("assets/minecraft/a".to_owned(), 0..body.len())]);
            Arc::new(OwnedLayer {
                bytes: body.into(),
                files,
            })
        }

        #[test]
        fn server_packs_shadow_the_selected_ones_topmost_first() {
            let mounted = Mounted {
                server: vec![layer(b"s1"), layer(b"s2")],
                selected: vec![layer(b"p1")],
            };
            let order: Vec<&[u8]> = mounted
                .layers()
                .filter_map(|l| l.get("assets/minecraft/a"))
                .collect();
            assert_eq!(order, [&b"s1"[..], b"s2", b"p1"]);
        }

        #[test]
        fn item_ids_keep_a_foreign_namespace() {
            assert_eq!(
                item_id("assets/minecraft/items/apple.json").as_deref(),
                Some("apple")
            );
            assert_eq!(
                item_id("assets/carsim/items/a/b.json").as_deref(),
                Some("carsim:a/b")
            );
            assert_eq!(item_id("assets/carsim/models/item/b.json"), None);
            assert_eq!(item_id("assets/carsim/items/b.png"), None);
        }

        #[test]
        fn foreign_files_are_listed_by_folder() {
            let listed = |key| foreign_file(key, "textures/block");
            assert_eq!(
                listed("assets/mypack/textures/block/a/b.png"),
                Some(("mypack", "textures/block/a/b.png"))
            );
            assert_eq!(listed("assets/minecraft/textures/block/b.png"), None);
            assert_eq!(listed("assets/mypack/textures/blocks/b.png"), None);
            assert_eq!(listed("assets/mypack/textures/item/b.png"), None);
        }

        fn files(names: &[&str]) -> OwnedLayer {
            let bytes: Vec<u8> = names.concat().into_bytes();
            let mut at = 0;
            let files = names
                .iter()
                .map(|name| {
                    let range = at..at + name.len();
                    at = range.end;
                    ((*name).to_owned(), range)
                })
                .collect();
            OwnedLayer {
                bytes: bytes.into(),
                files,
            }
        }

        #[test]
        fn metadata_walks_down_to_the_layer_with_the_image() {
            let (png, meta) = ("a.png", "a.png.mcmeta");
            let walk = |layers: &[OwnedLayer]| walk_metadata(layers.iter(), png, meta);
            let found = Some(Some(meta.as_bytes().to_vec()));

            assert_eq!(walk(&[files(&[png, meta])]), found);
            assert_eq!(walk(&[files(&[meta]), files(&[png])]), found);
            assert_eq!(walk(&[files(&[png]), files(&[png, meta])]), Some(None));
            assert_eq!(walk(&[files(&[png]), files(&[meta])]), Some(None));
            assert_eq!(walk(&[files(&["b.png"])]), None);
            assert_eq!(walk(&[files(&[meta])]), found);
        }
    }
}

pub(crate) const ARCHIVE_MAGIC: &[u8; 8] = b"MCASSET2";

#[cfg_attr(
    all(not(packed_assets), not(feature = "asset_download")),
    allow(dead_code)
)]
pub(crate) fn unpack(
    packed: Vec<u8>,
) -> Result<std::collections::HashMap<String, &'static [u8]>, String> {
    let (table, table_end) = read_table(&mut &packed[..])?;
    let mut at = table_end as usize;
    let mut blobs = Vec::with_capacity(table.len());
    for (_, blob_len) in &table {
        let end = at
            .checked_add(*blob_len as usize)
            .filter(|e| *e <= packed.len())
            .ok_or_else(|| "the asset archive ends mid-record".to_owned())?;
        blobs.push(at..end);
        at = end;
    }
    let bytes: &'static [u8] = Box::leak(packed.into_boxed_slice());
    let mut files = std::collections::HashMap::with_capacity(table.len());
    for ((path, _), blob) in table.into_iter().zip(blobs) {
        files.insert(path, &bytes[blob]);
    }
    Ok(files)
}

#[cfg_attr(
    all(
        not(packed_assets),
        not(feature = "asset_download"),
        not(feature = "audio")
    ),
    allow(dead_code)
)]
pub(crate) fn read_table(
    from: &mut impl std::io::Read,
) -> Result<(Vec<(String, u32)>, u64), String> {
    use std::io::Read;

    const SHORT: &str = "the asset archive ends mid-record";
    fn u32_le(from: &mut impl Read) -> Result<u32, String> {
        let mut n = [0u8; 4];
        from.read_exact(&mut n).map_err(|_| SHORT.to_owned())?;
        Ok(u32::from_le_bytes(n))
    }

    let mut magic = [0u8; 8];
    from.read_exact(&mut magic).map_err(|_| SHORT.to_owned())?;
    if magic != *ARCHIVE_MAGIC {
        return Err("this is not an asset archive (bad magic)".to_owned());
    }
    let count = u32_le(from)? as usize;
    let mut table = Vec::with_capacity(count.min(1 << 16));
    let mut consumed = 12u64;
    for _ in 0..count {
        let key_len = u32_le(from)?;
        let mut key = Vec::new();
        from.by_ref()
            .take(u64::from(key_len))
            .read_to_end(&mut key)
            .map_err(|_| SHORT.to_owned())?;
        if key.len() != key_len as usize {
            return Err(SHORT.to_owned());
        }
        let key = String::from_utf8(key).map_err(|_| "an asset path is not utf-8".to_owned())?;
        let blob_len = u32_le(from)?;
        consumed += 8 + u64::from(key_len);
        table.push((key, blob_len));
    }
    Ok((table, consumed))
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use bevy::android::android_activity::AndroidApp;

    const ARCHIVE: &str = "assets.bin";
    const LAUNCH: &str = "launch.txt";
    const ENV: &str = "env.txt";

    fn entry(app: &AndroidApp, name: &str) -> Option<Vec<u8>> {
        let name = std::ffi::CString::new(name).ok()?;
        let mut asset = app.asset_manager().open(&name)?;
        asset.buffer().ok().map(<[u8]>::to_vec)
    }

    pub(crate) fn read_apk_archive(app: &AndroidApp) -> Result<Vec<u8>, String> {
        entry(app, ARCHIVE).ok_or_else(|| format!("{ARCHIVE} is not in the apk"))
    }

    pub(crate) fn launch_target(app: &AndroidApp) -> (Option<String>, Option<String>) {
        let Some(text) = entry(app, LAUNCH).and_then(|b| String::from_utf8(b).ok()) else {
            return (None, None);
        };
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        let address = lines.next().map(str::to_owned);
        let username = lines.next().map(str::to_owned);
        (username, address)
    }

    pub(crate) fn apply_env(app: &AndroidApp) {
        if let Some(text) = entry(app, ENV).and_then(|b| String::from_utf8(b).ok()) {
            apply_env_text(&text, "env");
        }
        #[cfg(feature = "budget")]
        {
            let Some(path) = app.external_data_path().map(|dir| dir.join(ENV)) else {
                crate::step("env (external): no external files directory");
                return;
            };
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    crate::step(&format!("env (external): applying {}", path.display()));
                    apply_env_text(&text, "env (external)");
                }
                Err(_) => crate::step(&format!("env (external): none at {}", path.display())),
            }
        }
    }

    fn apply_env_text(text: &str, source: &str) {
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            if key.is_empty() {
                continue;
            }
            crate::step(&format!("{source}: {key} set"));
            unsafe { std::env::set_var(key, value) };
        }
    }
}

#[cfg(all(test, not(packed_assets)))]
mod tests {
    use super::*;

    #[test]
    fn only_a_path_under_a_root_is_inside_the_assets() {
        let root = crate::assets_root();
        assert!(inside_assets(root));
        assert!(inside_assets(&root.join("textures/block/dirt.png")));
        assert!(inside_assets(
            &crate::datapack_root().join("worldgen/biome")
        ));

        assert!(!inside_assets(&root.join("textures/../../secret.png")));
        assert!(!inside_assets(&root.join("..")));
        assert!(!inside_assets(&root.join("/dev/zero")));
        #[cfg(windows)]
        for name in [
            r"\\host\share\a.png",
            "//host/share/a.png",
            r"C:\a.png",
            "C:a.png",
        ] {
            assert!(!inside_assets(&root.join(name)), "{name}");
        }
    }

    #[test]
    fn a_path_outside_the_assets_reads_as_missing() {
        let outside = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert!(outside.is_file());
        assert!(read_base(&outside).is_none());
        assert!(read_dir_base(&outside.with_file_name("src")).is_empty());
        assert!(walk_base(&outside.with_file_name("src")).is_empty());
    }
}
