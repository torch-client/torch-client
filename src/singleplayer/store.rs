use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

#[cfg(not(target_arch = "wasm32"))]
mod disk;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use disk::*;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::*;

static MEASURED: std::sync::Mutex<Option<(String, Option<u64>)>> = std::sync::Mutex::new(None);

pub(crate) fn measure(folder: &str) {
    *MEASURED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((folder.to_owned(), None));
    start_measure(folder.to_owned());
}

pub(crate) fn measured(folder: &str) -> Option<u64> {
    let slot = MEASURED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    slot.as_ref()
        .filter(|(name, _)| name == folder)
        .and_then(|(_, size)| *size)
}

fn set_measured(folder: &str, bytes: u64) {
    let mut slot = MEASURED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((name, size)) = slot.as_mut()
        && name.as_str() == folder
    {
        *size = Some(bytes);
    }
}

const WORLD_FILE: &str = "world.json";
const MAX_FILE_NAME: usize = 255;
const FALLBACK_FOLDER: &str = "World";

const ILLEGAL_FILE_CHARACTERS: [char; 15] = [
    '/', '\n', '\r', '\t', '\0', '\u{c}', '`', '?', '*', '\\', '<', '>', '|', '"', ':',
];
const RESERVED_NAMES: [&str; 6] = ["COM", "CLOCK$", "CON", "PRN", "AUX", "NUL"];

const K_NAME: &str = "name";
const K_GAME_MODE: &str = "gameMode";
const K_DIFFICULTY: &str = "difficulty";
const K_ALLOW_COMMANDS: &str = "allowCommands";
const K_SEED: &str = "seed";
const K_WORLD_TYPE: &str = "worldType";
const K_FLAT_PRESET: &str = "flatPreset";
const K_SINGLE_BIOME: &str = "singleBiome";
const K_GENERATE_STRUCTURES: &str = "generateStructures";
const K_BONUS_CHEST: &str = "bonusChest";
const K_GAME_RULES: &str = "gameRules";
const K_EXPERIMENTS: &str = "experiments";
const K_DATA_PACKS: &str = "dataPacks";
const K_LAST_PLAYED: &str = "lastPlayed";
const K_VERSION: &str = "version";
const K_RULES_APPLIED: &str = "gameRulesApplied";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum GameMode {
    #[default]
    Survival,
    Hardcore,
    Creative,
}

impl GameMode {
    pub const ALL: [GameMode; 3] = [GameMode::Survival, GameMode::Hardcore, GameMode::Creative];

    pub fn key(self) -> &'static str {
        match self {
            GameMode::Survival => "survival",
            GameMode::Hardcore => "hardcore",
            GameMode::Creative => "creative",
        }
    }

    fn from_key(key: &str) -> Option<GameMode> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum Difficulty {
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 4] = [
        Difficulty::Peaceful,
        Difficulty::Easy,
        Difficulty::Normal,
        Difficulty::Hard,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Difficulty::Peaceful => "peaceful",
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
        }
    }

    fn from_key(key: &str) -> Option<Difficulty> {
        Self::ALL.into_iter().find(|d| d.key() == key)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct WorldSettings {
    pub name: String,
    pub game_mode: GameMode,
    pub difficulty: Difficulty,
    pub allow_commands: Option<bool>,
    pub seed: String,
    pub world_type: String,
    pub flat_preset: String,
    pub single_biome: String,
    pub generate_structures: bool,
    pub bonus_chest: bool,
    pub game_rules: BTreeMap<String, String>,
    pub experiments: Vec<String>,
    pub data_packs: Vec<String>,
}

impl Default for WorldSettings {
    fn default() -> Self {
        WorldSettings {
            name: String::new(),
            game_mode: GameMode::default(),
            difficulty: Difficulty::default(),
            allow_commands: None,
            seed: String::new(),
            world_type: "minecraft:normal".to_string(),
            flat_preset: String::new(),
            single_biome: String::new(),
            generate_structures: true,
            bonus_chest: false,
            game_rules: BTreeMap::new(),
            experiments: Vec::new(),
            data_packs: Vec::new(),
        }
    }
}

impl WorldSettings {
    pub fn is_hardcore(&self) -> bool {
        self.game_mode == GameMode::Hardcore
    }

    pub fn effective_difficulty(&self) -> Difficulty {
        if self.is_hardcore() {
            Difficulty::Hard
        } else {
            self.difficulty
        }
    }

    pub fn effective_allow_commands(&self) -> bool {
        if self.is_hardcore() {
            return false;
        }
        self.allow_commands
            .unwrap_or(self.game_mode == GameMode::Creative)
    }

    pub fn effective_bonus_chest(&self) -> bool {
        !self.is_hardcore() && self.bonus_chest
    }
}

#[derive(Clone, Debug)]
pub(crate) struct WorldSummary {
    pub folder: String,
    pub settings: WorldSettings,
    pub last_played: u64,
    pub version: String,
    pub locked: bool,
    pub icon: Option<PathBuf>,
    pub rules_applied: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BackupStatus {
    None,
    FileFixingRequired,
    Downgrade,
}

impl WorldSummary {
    pub fn backup_status(&self, current: &str) -> BackupStatus {
        if self.version.is_empty() {
            return BackupStatus::FileFixingRequired;
        }
        match compare_versions(&self.version, current) {
            Ordering::Less => BackupStatus::FileFixingRequired,
            Ordering::Equal => BackupStatus::None,
            Ordering::Greater => BackupStatus::Downgrade,
        }
    }
}

pub(crate) fn compare_versions(a: &str, b: &str) -> Ordering {
    fn parts(v: &str) -> Vec<u64> {
        v.split('.')
            .map(|part| {
                let digits = part
                    .find(|c: char| !c.is_ascii_digit())
                    .map_or(part, |end| &part[..end]);
                digits.parse().unwrap_or(0)
            })
            .collect()
    }
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let ord = a
            .get(i)
            .copied()
            .unwrap_or(0)
            .cmp(&b.get(i).copied().unwrap_or(0));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    Ordering::Equal
}

fn compare(a: &WorldSummary, b: &WorldSummary) -> Ordering {
    b.last_played
        .cmp(&a.last_played)
        .then_with(|| a.folder.encode_utf16().cmp(b.folder.encode_utf16()))
}

fn from_json(folder: &str, json: &Value) -> Result<WorldSummary, String> {
    let map = json
        .as_object()
        .ok_or_else(|| format!("{WORLD_FILE} is not a JSON object"))?;
    let defaults = WorldSettings::default();
    let text = |key: &str| map.get(key).and_then(Value::as_str);
    let flag = |key: &str| map.get(key).and_then(Value::as_bool);
    let list = |key: &str| -> Vec<String> {
        map.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let name = match text(K_NAME) {
        Some(n) if !n.is_empty() => n.to_string(),
        _ => folder.to_string(),
    };
    let game_rules = map
        .get(K_GAME_RULES)
        .and_then(Value::as_object)
        .map(|rules| {
            rules
                .iter()
                .map(|(k, v)| {
                    (
                        k.clone(),
                        v.as_str().map_or_else(|| v.to_string(), str::to_string),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let settings = WorldSettings {
        name,
        game_mode: text(K_GAME_MODE)
            .and_then(GameMode::from_key)
            .unwrap_or_default(),
        difficulty: text(K_DIFFICULTY)
            .and_then(Difficulty::from_key)
            .unwrap_or_default(),
        allow_commands: flag(K_ALLOW_COMMANDS),
        seed: text(K_SEED).unwrap_or_default().to_string(),
        world_type: text(K_WORLD_TYPE).map_or(defaults.world_type, str::to_string),
        flat_preset: text(K_FLAT_PRESET).unwrap_or_default().to_string(),
        single_biome: text(K_SINGLE_BIOME).unwrap_or_default().to_string(),
        generate_structures: flag(K_GENERATE_STRUCTURES).unwrap_or(defaults.generate_structures),
        bonus_chest: flag(K_BONUS_CHEST).unwrap_or(defaults.bonus_chest),
        game_rules,
        experiments: list(K_EXPERIMENTS),
        data_packs: list(K_DATA_PACKS),
    };
    Ok(WorldSummary {
        folder: folder.to_string(),
        settings,
        last_played: map.get(K_LAST_PLAYED).and_then(Value::as_u64).unwrap_or(0),
        version: text(K_VERSION).unwrap_or_default().to_string(),
        locked: false,
        icon: None,
        rules_applied: flag(K_RULES_APPLIED).unwrap_or(false),
    })
}

fn new_summary(folder: String, settings: &WorldSettings) -> WorldSummary {
    WorldSummary {
        folder,
        settings: settings.clone(),
        last_played: now_millis(),
        version: crate::ASSET_VERSION.to_string(),
        locked: false,
        icon: None,
        rules_applied: false,
    }
}

fn write_fields(map: &mut Map<String, Value>, summary: &WorldSummary) {
    let s = &summary.settings;
    let strings = |v: &[String]| Value::Array(v.iter().cloned().map(Value::String).collect());
    map.insert(K_NAME.into(), Value::String(s.name.clone()));
    map.insert(K_GAME_MODE.into(), Value::String(s.game_mode.key().into()));
    map.insert(
        K_DIFFICULTY.into(),
        Value::String(s.difficulty.key().into()),
    );
    match s.allow_commands {
        Some(on) => map.insert(K_ALLOW_COMMANDS.into(), Value::Bool(on)),
        None => map.remove(K_ALLOW_COMMANDS),
    };
    map.insert(K_SEED.into(), Value::String(s.seed.clone()));
    map.insert(K_WORLD_TYPE.into(), Value::String(s.world_type.clone()));
    map.insert(K_FLAT_PRESET.into(), Value::String(s.flat_preset.clone()));
    map.insert(K_SINGLE_BIOME.into(), Value::String(s.single_biome.clone()));
    map.insert(
        K_GENERATE_STRUCTURES.into(),
        Value::Bool(s.generate_structures),
    );
    map.insert(K_BONUS_CHEST.into(), Value::Bool(s.bonus_chest));
    let rules = s
        .game_rules
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    map.insert(K_GAME_RULES.into(), Value::Object(rules));
    map.insert(K_EXPERIMENTS.into(), strings(&s.experiments));
    map.insert(K_DATA_PACKS.into(), strings(&s.data_packs));
    map.insert(K_LAST_PLAYED.into(), Value::from(summary.last_played));
    map.insert(K_VERSION.into(), Value::String(summary.version.clone()));
    map.insert(K_RULES_APPLIED.into(), Value::Bool(summary.rules_applied));
}

fn parse(folder: &str, text: &str) -> Result<WorldSummary, String> {
    let json: Value =
        serde_json::from_str(text).map_err(|e| format!("{WORLD_FILE} is not valid JSON: {e}"))?;
    from_json(folder, &json)
}

fn edited(
    existing: Result<String, String>,
    must_exist: bool,
    edit: impl FnOnce(&mut Map<String, Value>),
) -> Result<String, String> {
    let existing = existing.and_then(|text| match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(format!("{WORLD_FILE} is not a JSON object")),
        Err(e) => Err(format!("{WORLD_FILE} is not valid JSON: {e}")),
    });
    let mut map = match existing {
        Ok(map) => map,
        Err(e) if must_exist => return Err(e),
        Err(_) => Map::new(),
    };
    edit(&mut map);
    serde_json::to_string_pretty(&Value::Object(map)).map_err(|e| e.to_string())
}

fn available_or_fallback(name: &str, free: &dyn Fn(&str) -> std::io::Result<bool>) -> String {
    let trimmed = java_trim(name);
    let base = if trimmed.is_empty() {
        FALLBACK_FOLDER
    } else {
        trimmed
    };
    match find_available_name(base, free) {
        Ok(folder) => folder,
        Err(e) => {
            crate::log_warn!("worlds", "no folder for {base:?}: {e}");
            find_available_name(FALLBACK_FOLDER, free).unwrap_or_else(|e| {
                crate::log_error!("worlds", "no folder for {FALLBACK_FOLDER:?}: {e}");
                FALLBACK_FOLDER.to_string()
            })
        }
    }
}

fn find_available_name(
    name: &str,
    free: &dyn Fn(&str) -> std::io::Result<bool>,
) -> std::io::Result<String> {
    let mut base = sanitize_name(name);
    if !is_path_part_portable(&base) {
        base = format!("_{base}_");
    }
    let base = truncate_utf16(&base, MAX_FILE_NAME).to_string();
    let mut count = 0u32;
    loop {
        let candidate = if count == 0 {
            base.clone()
        } else {
            let suffix = format!(" ({count})");
            format!(
                "{}{suffix}",
                truncate_utf16(&base, MAX_FILE_NAME - suffix.len())
            )
        };
        if free(&candidate)? {
            return Ok(candidate);
        }
        count += 1;
    }
}

fn sanitize_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if ILLEGAL_FILE_CHARACTERS.contains(&c) || matches!(c, '.' | '/' | '"') {
                '_'
            } else {
                c
            }
        })
        .collect()
}

fn is_path_part_portable(name: &str) -> bool {
    if name.ends_with('.') {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default();
    !is_reserved_stem(stem)
}

fn is_reserved_stem(stem: &str) -> bool {
    if RESERVED_NAMES.iter().any(|r| stem.eq_ignore_ascii_case(r)) {
        return true;
    }
    let bytes = stem.as_bytes();
    bytes.len() == 4
        && (bytes[..3].eq_ignore_ascii_case(b"COM") || bytes[..3].eq_ignore_ascii_case(b"LPT"))
        && (b'1'..=b'9').contains(&bytes[3])
}

fn truncate_utf16(s: &str, max: usize) -> &str {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        units += c.len_utf16();
        if units > max {
            return &s[..i];
        }
    }
    s
}

pub(crate) fn java_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c <= ' ')
}

pub(crate) fn parse_seed(seed: &str) -> Option<i64> {
    let seed = java_trim(seed);
    if seed.is_empty() {
        return None;
    }
    Some(
        seed.parse::<i64>()
            .unwrap_or_else(|_| i64::from(java_hash(seed))),
    )
}

fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, unit| {
        h.wrapping_mul(31).wrapping_add(i32::from(unit))
    })
}

fn check_folder(folder: &str) -> Result<(), String> {
    let bad = folder.is_empty()
        || folder == "."
        || folder == ".."
        || folder.contains(['/', '\\', '\0'])
        || Path::new(folder).is_absolute();
    if bad {
        Err(format!("Invalid world folder name: {folder:?}"))
    } else {
        Ok(())
    }
}

pub(crate) fn now_millis() -> u64 {
    crate::platform::time::SystemTime::now()
        .duration_since(crate::platform::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_seed_matches_world_options() {
        assert_eq!(parse_seed(""), None);
        assert_eq!(parse_seed(" \t\n"), None);
        assert_eq!(parse_seed(" 42 "), Some(42));
        assert_eq!(parse_seed("-9223372036854775808"), Some(i64::MIN));
        assert_eq!(parse_seed("test1"), Some(110_251_487));
        assert_eq!(parse_seed("\u{1F600}"), Some(1_772_899));
        assert_eq!(parse_seed("polygenelubricants"), Some(-2_147_483_648));
        assert_eq!(
            parse_seed("9223372036854775808"),
            Some(i64::from(java_hash("9223372036854775808")))
        );
    }

    #[test]
    fn effective_rules_follow_world_creation_ui_state() {
        let mut s = WorldSettings {
            difficulty: Difficulty::Easy,
            bonus_chest: true,
            ..WorldSettings::default()
        };
        assert_eq!(s.effective_difficulty(), Difficulty::Easy);
        assert!(!s.effective_allow_commands());
        assert!(s.effective_bonus_chest());

        s.game_mode = GameMode::Creative;
        assert!(s.effective_allow_commands());
        s.allow_commands = Some(false);
        assert!(!s.effective_allow_commands());

        s.game_mode = GameMode::Hardcore;
        s.allow_commands = Some(true);
        assert!(s.is_hardcore());
        assert_eq!(s.effective_difficulty(), Difficulty::Hard);
        assert!(!s.effective_allow_commands());
        assert!(!s.effective_bonus_chest());
    }

    pub(super) fn sample() -> WorldSummary {
        let mut settings = WorldSettings {
            name: "Test".into(),
            game_mode: GameMode::Creative,
            difficulty: Difficulty::Peaceful,
            allow_commands: Some(false),
            seed: "test1".into(),
            bonus_chest: true,
            experiments: vec!["minecraft:trade_rebalance".into()],
            data_packs: vec!["vanilla".into()],
            ..WorldSettings::default()
        };
        settings
            .game_rules
            .insert("doDaylightCycle".into(), "false".into());
        WorldSummary {
            folder: "Test".into(),
            settings,
            last_played: 1_700_000_000_000,
            version: "26.2".into(),
            locked: false,
            icon: None,
            rules_applied: true,
        }
    }

    #[test]
    fn json_round_trip_keeps_unknown_fields() {
        let summary = sample();
        let mut map = match serde_json::from_str::<Value>(r#"{"name":"Old","futureField":{"a":1}}"#)
            .unwrap()
        {
            Value::Object(map) => map,
            _ => unreachable!(),
        };
        write_fields(&mut map, &summary);
        assert_eq!(map["futureField"], serde_json::json!({"a": 1}));
        let back = from_json("Test", &Value::Object(map)).unwrap();
        assert_eq!(back.settings, summary.settings);
        assert_eq!(back.last_played, summary.last_played);
        assert_eq!(back.version, summary.version);
    }

    #[test]
    fn list_order_follows_level_summary() {
        let mut a = sample();
        let mut b = sample();
        let mut c = sample();
        a.folder = "b".into();
        a.last_played = 5;
        b.folder = "a".into();
        b.last_played = 5;
        c.folder = "z".into();
        c.last_played = 9;
        let mut list = [a, b, c];
        list.sort_by(compare);
        let order: Vec<&str> = list.iter().map(|s| s.folder.as_str()).collect();
        assert_eq!(order, ["z", "a", "b"]);
    }

    #[test]
    fn versions_compare_by_number() {
        use Ordering::*;
        assert_eq!(compare_versions("1.21.11", "26.1"), Less);
        assert_eq!(compare_versions("26.1", "26.2"), Less);
        assert_eq!(compare_versions("26.2", "26.3"), Less);
        assert_eq!(compare_versions("26.3", "26.3.0"), Equal);
        assert_eq!(compare_versions("26.3.1", "26.3"), Greater);
        assert_eq!(compare_versions("1.9", "1.10"), Less);
        assert_eq!(compare_versions("27.1", "26.3"), Greater);

        let mut s = sample();
        s.version = "26.2".into();
        assert_eq!(s.backup_status("26.3"), BackupStatus::FileFixingRequired);
        s.version = String::new();
        assert_eq!(s.backup_status("26.3"), BackupStatus::FileFixingRequired);
        s.version = "26.3".into();
        assert_eq!(s.backup_status("26.3"), BackupStatus::None);
        s.version = "26.4".into();
        assert_eq!(s.backup_status("26.3"), BackupStatus::Downgrade);
    }

    #[test]
    fn folder_names_cannot_leave_the_saves_folder() {
        for bad in ["", ".", "..", "a/b", "a\\b", "/abs"] {
            assert!(check_folder(bad).is_err(), "{bad:?}");
        }
        assert!(check_folder("New World (1)").is_ok());
    }
}
