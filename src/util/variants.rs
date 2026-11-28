use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use crate::util::{datapack, identifier};

pub(crate) struct MobVariant {
    pub(crate) asset_id: String,
    pub(crate) baby_asset_id: Option<String>,
    pub(crate) model: Option<String>,
}

impl MobVariant {
    pub(crate) fn texture(&self, is_baby: bool) -> &str {
        match (is_baby, &self.baby_asset_id) {
            (true, Some(path)) => path,
            _ => &self.asset_id,
        }
    }

    pub(crate) fn model(&self) -> Option<&str> {
        self.model.as_deref()
    }
}

pub(crate) struct WolfAssets {
    wild: String,
    tame: String,
    angry: String,
}

pub(crate) struct WolfVariant {
    assets: WolfAssets,
    baby_assets: Option<WolfAssets>,
}

impl WolfVariant {
    pub(crate) fn texture(&self, tame: bool, angry: bool, is_baby: bool) -> &str {
        let set = match (is_baby, &self.baby_assets) {
            (true, Some(baby)) => baby,
            _ => &self.assets,
        };
        if tame {
            &set.tame
        } else if angry {
            &set.angry
        } else {
            &set.wild
        }
    }
}

pub(crate) struct PaintingVariant {
    pub(crate) asset_id: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) title: Option<azalea_chat::FormattedText>,
    pub(crate) author: Option<azalea_chat::FormattedText>,
}

struct Variants {
    cat: HashMap<String, MobVariant>,
    cow: HashMap<String, MobVariant>,
    pig: HashMap<String, MobVariant>,
    chicken: HashMap<String, MobVariant>,
    frog: HashMap<String, MobVariant>,
    wolf: HashMap<String, WolfVariant>,
    painting: HashMap<String, PaintingVariant>,
    unplaceable_paintings: Vec<String>,
}

static VARIANTS: OnceLock<Variants> = OnceLock::new();

fn variants() -> &'static Variants {
    VARIANTS.get_or_init(|| {
        let painting = painting_registry();
        let unplaceable_paintings = read_unplaceable_paintings(&painting);
        Variants {
            cat: mob_registry("cat_variant"),
            cow: mob_registry("cow_variant"),
            pig: mob_registry("pig_variant"),
            chicken: mob_registry("chicken_variant"),
            frog: mob_registry("frog_variant"),
            wolf: wolf_registry(),
            painting,
            unplaceable_paintings,
        }
    })
}

fn read_unplaceable_paintings(paintings: &HashMap<String, PaintingVariant>) -> Vec<String> {
    let placeable: Vec<String> = datapack::entry("tags/painting_variant", "placeable")
        .and_then(|tag| {
            let values = tag.get("values")?.as_array()?;
            Some(
                values
                    .iter()
                    .filter_map(datapack::bare_id)
                    .map(str::to_owned)
                    .collect(),
            )
        })
        .unwrap_or_default();
    let mut out: Vec<(&String, &PaintingVariant)> = paintings
        .iter()
        .filter(|(id, _)| !placeable.contains(id))
        .collect();
    out.sort_by_key(|&(id, v)| (v.width * v.height, v.width, id));
    out.into_iter().map(|(id, _)| id.clone()).collect()
}

fn painting_registry() -> HashMap<String, PaintingVariant> {
    datapack::entries("painting_variant")
        .into_iter()
        .filter_map(|(id, json)| {
            let size = |key: &str| json.get(key).and_then(Value::as_u64).map(|v| v as u32);
            let text = |key: &str| {
                json.get(key)
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
            };
            let variant = PaintingVariant {
                asset_id: datapack::bare_id(json.get("asset_id")?)?.to_owned(),
                width: size("width")?,
                height: size("height")?,
                title: text("title"),
                author: text("author"),
            };
            Some((id, variant))
        })
        .collect()
}

fn mob_registry(registry: &str) -> HashMap<String, MobVariant> {
    datapack::entries(registry)
        .into_iter()
        .filter_map(|(id, json)| {
            let asset_id = datapack::bare_id(json.get("asset_id")?)?.to_owned();
            let baby_asset_id = json
                .get("baby_asset_id")
                .and_then(datapack::bare_id)
                .map(str::to_owned);
            let model = json.get("model").and_then(Value::as_str).map(str::to_owned);
            Some((
                id,
                MobVariant {
                    asset_id,
                    baby_asset_id,
                    model,
                },
            ))
        })
        .collect()
}

fn wolf_registry() -> HashMap<String, WolfVariant> {
    datapack::entries("wolf_variant")
        .into_iter()
        .filter_map(|(id, json)| {
            let assets = wolf_assets(json.get("assets")?)?;
            let baby_assets = json.get("baby_assets").and_then(wolf_assets);
            Some((
                id,
                WolfVariant {
                    assets,
                    baby_assets,
                },
            ))
        })
        .collect()
}

fn wolf_assets(value: &Value) -> Option<WolfAssets> {
    Some(WolfAssets {
        wild: datapack::bare_id(value.get("wild")?)?.to_owned(),
        tame: datapack::bare_id(value.get("tame")?)?.to_owned(),
        angry: datapack::bare_id(value.get("angry")?)?.to_owned(),
    })
}

fn key(id: &str) -> &str {
    id.rsplit(':').next().unwrap_or(id)
}

pub(crate) fn cat(id: &str) -> Option<&'static MobVariant> {
    variants().cat.get(key(id))
}

pub(crate) fn cow(id: &str) -> Option<&'static MobVariant> {
    variants().cow.get(key(id))
}

pub(crate) fn pig(id: &str) -> Option<&'static MobVariant> {
    variants().pig.get(key(id))
}

pub(crate) fn chicken(id: &str) -> Option<&'static MobVariant> {
    variants().chicken.get(key(id))
}

pub(crate) fn frog(id: &str) -> Option<&'static MobVariant> {
    variants().frog.get(key(id))
}

pub(crate) fn wolf(id: &str) -> Option<&'static WolfVariant> {
    variants().wolf.get(key(id))
}

pub(crate) fn painting(id: &str) -> Option<&'static PaintingVariant> {
    if id.starts_with(SERVER_PREFIX) {
        return server_painting(id).map(|(v, _)| v);
    }
    match id.split_once(':') {
        None | Some((identifier::DEFAULT_NAMESPACE, _)) => variants().painting.get(key(id)),
        Some(_) => None,
    }
}

const SERVER_PREFIX: &str = "#painting/";

const MAX_SERVER_PAINTINGS: usize = 256;

const MAX_PAINTING_SIDE: i32 = 16;

const MAX_ID: usize = 256;

const MAX_TEXT: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum PaintingOrigin {
    Direct { asset_id: String },
    Registry(String),
}

struct ServerPainting {
    variant: PaintingVariant,
    origin: PaintingOrigin,
}

type Content = (
    PaintingOrigin,
    u32,
    u32,
    String,
    Option<String>,
    Option<String>,
);

#[derive(Default)]
struct ServerPaintings {
    by_key: HashMap<&'static str, &'static ServerPainting>,
    by_content: HashMap<Content, &'static str>,
    by_registry: HashMap<(String, i32, i32, String), &'static str>,
}

crate::util::global! {
    fn server_paintings() -> std::sync::Mutex<ServerPaintings>
}

pub(crate) fn server_painting(
    key: &str,
) -> Option<(&'static PaintingVariant, &'static PaintingOrigin)> {
    let table = server_paintings()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    table.by_key.get(key).map(|e| (&e.variant, &e.origin))
}

pub(crate) fn painting_from_direct(
    d: &azalea_inventory::components::PaintingVariantData,
) -> Option<&'static str> {
    let asset_id = identifier::parse(&d.asset_id.to_string())?;
    let origin = PaintingOrigin::Direct {
        asset_id: asset_id.clone(),
    };
    keep(
        origin,
        d.width,
        d.height,
        &asset_id,
        d.title.clone(),
        d.author.clone(),
    )
}

pub(crate) fn painting_from_registry(
    registries: &azalea_core::registry_holder::RegistryHolder,
    id: &azalea_registry::identifier::Identifier,
) -> String {
    let vanilla = id.namespace() == identifier::DEFAULT_NAMESPACE;
    let fallback = || {
        if vanilla {
            id.path().to_owned()
        } else {
            id.to_string()
        }
    };
    static REGISTRY: std::sync::LazyLock<azalea_registry::identifier::Identifier> =
        std::sync::LazyLock::new(|| {
            azalea_registry::identifier::Identifier::from("painting_variant")
        });
    let Some(entry) = registries.extra.get(&*REGISTRY).and_then(|r| r.map.get(id)) else {
        return fallback();
    };
    let (Some(width), Some(height), Some(asset)) = (
        entry.int("width"),
        entry.int("height"),
        entry.string("asset_id"),
    ) else {
        return fallback();
    };
    let Some(asset_id) = identifier::parse(&asset.to_string()) else {
        return fallback();
    };
    if vanilla
        && let Some(bundled) = variants().painting.get(id.path())
        && (bundled.width as i32, bundled.height as i32) == (width, height)
        && asset_id.strip_prefix("minecraft:") == Some(bundled.asset_id.as_str())
    {
        return id.path().to_owned();
    }
    let memo = (id.to_string(), width, height, asset_id.clone());
    let lock = || {
        server_paintings()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    if let Some(&key) = lock().by_registry.get(&memo) {
        return key.to_owned();
    }
    let text = |k: &str| {
        entry
            .get(k)
            .and_then(crate::client::chat_text::from_nbt_tag)
    };
    let origin = PaintingOrigin::Registry(memo.0.clone());
    let Some(key) = keep(
        origin,
        width,
        height,
        &asset_id,
        text("title"),
        text("author"),
    ) else {
        return fallback();
    };
    lock().by_registry.insert(memo, key);
    key.to_owned()
}

fn keep(
    origin: PaintingOrigin,
    width: i32,
    height: i32,
    asset_id: &str,
    title: Option<azalea_chat::FormattedText>,
    author: Option<azalea_chat::FormattedText>,
) -> Option<&'static str> {
    let side = 1..=MAX_PAINTING_SIDE;
    if !side.contains(&width) || !side.contains(&height) || asset_id.len() > MAX_ID {
        return None;
    }
    if let PaintingOrigin::Registry(id) = &origin
        && id.len() > MAX_ID
    {
        return None;
    }
    let (namespace, path) = asset_id.split_once(':')?;
    if namespace != identifier::DEFAULT_NAMESPACE
        || path.is_empty()
        || path.split('/').any(|seg| seg == "." || seg == "..")
    {
        return None;
    }
    let (mut title, mut author) = (title, author);
    let (mut title_text, mut author_text) = (
        title.as_ref().map(|t| format!("{t:?}")),
        author.as_ref().map(|t| format!("{t:?}")),
    );
    if title_text.as_ref().map_or(0, String::len) + author_text.as_ref().map_or(0, String::len)
        > MAX_TEXT
    {
        (title, author, title_text, author_text) = (None, None, None, None);
    }
    let (width, height) = (width as u32, height as u32);
    let content: Content = (
        origin.clone(),
        width,
        height,
        asset_id.to_owned(),
        title_text,
        author_text,
    );
    let mut table = server_paintings()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(&key) = table.by_content.get(&content) {
        return Some(key);
    }
    if table.by_key.len() >= MAX_SERVER_PAINTINGS {
        return None;
    }
    let key: &'static str =
        Box::leak(format!("{SERVER_PREFIX}{}", table.by_key.len()).into_boxed_str());
    let entry: &'static ServerPainting = Box::leak(Box::new(ServerPainting {
        variant: PaintingVariant {
            asset_id: path.to_owned(),
            width,
            height,
            title,
            author,
        },
        origin,
    }));
    table.by_key.insert(key, entry);
    table.by_content.insert(content, key);
    Some(key)
}

pub(crate) fn unplaceable_paintings() -> &'static [String] {
    &variants().unplaceable_paintings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn direct(width: i32, height: i32, asset: &str) -> Option<&'static str> {
        painting_from_direct(&azalea_inventory::components::PaintingVariantData {
            width,
            height,
            asset_id: azalea_registry::identifier::Identifier::new(asset),
            title: None,
            author: None,
        })
    }

    #[test]
    fn inline_painting_keys_resolve() {
        let k = direct(4, 3, "minecraft:skeleton").unwrap();
        assert!(k.starts_with(SERVER_PREFIX) && !k.contains(':'));
        assert_eq!(direct(4, 3, "skeleton"), Some(k));
        let v = painting(k).unwrap();
        assert_eq!((v.width, v.height, v.asset_id.as_str()), (4, 3, "skeleton"));
        assert!(
            matches!(server_painting(k), Some((_, PaintingOrigin::Direct { asset_id })) if asset_id == "minecraft:skeleton")
        );
        let other = direct(1, 1, "minecraft:art/a").unwrap();
        assert_ne!(other, k);
        assert_eq!(painting(other).unwrap().asset_id, "art/a");
        assert_eq!(direct(1, 1, "foo:art/a"), None);
        assert_eq!(direct(17, 1, "minecraft:kebab"), None);
        assert_eq!(direct(0, 1, "minecraft:kebab"), None);
        assert_eq!(direct(1, 1, "minecraft:../x"), None);
        assert_eq!(direct(1, 1, "minecraft:a:b"), None);
        assert_eq!(direct(1, 1, "minecraft:"), None);
        assert_eq!(direct(1, 1, "Bad:x"), None);
        assert_eq!(
            direct(1, 1, &format!("minecraft:{}", "a".repeat(300))),
            None
        );
        assert!(painting("foo:kebab").is_none());
    }

    fn mob(asset: &str, baby: Option<&str>, model: Option<&str>) -> MobVariant {
        MobVariant {
            asset_id: asset.to_owned(),
            baby_asset_id: baby.map(str::to_owned),
            model: model.map(str::to_owned),
        }
    }

    #[test]
    fn a_baby_without_its_own_asset_wears_the_adult_texture() {
        let frog = mob("entity/frog/frog_warm", None, None);
        assert_eq!(frog.texture(false), "entity/frog/frog_warm");
        assert_eq!(frog.texture(true), "entity/frog/frog_warm");

        let cow = mob(
            "entity/cow/cow_cold",
            Some("entity/cow/cow_cold_baby"),
            Some("cold"),
        );
        assert_eq!(cow.texture(true), "entity/cow/cow_cold_baby");
        assert_eq!(cow.model(), Some("cold"));
    }

    #[test]
    fn a_wolf_picks_tame_over_angry() {
        let set = |suffix: &str| WolfAssets {
            wild: format!("wolf{suffix}"),
            tame: format!("wolf_tame{suffix}"),
            angry: format!("wolf_angry{suffix}"),
        };
        let pale = WolfVariant {
            assets: set(""),
            baby_assets: Some(set("_baby")),
        };
        assert_eq!(pale.texture(false, false, false), "wolf");
        assert_eq!(pale.texture(false, true, false), "wolf_angry");
        assert_eq!(pale.texture(true, true, false), "wolf_tame");
        assert_eq!(pale.texture(true, false, true), "wolf_tame_baby");
    }

    #[test]
    fn a_namespaced_id_and_a_bare_one_are_the_same_key() {
        assert_eq!(key("minecraft:black"), "black");
        assert_eq!(key("black"), "black");
    }
}
