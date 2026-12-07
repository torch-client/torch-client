pub(crate) use super::library::{Locator, TW_LOCATE_FOUND, TW_LOCATE_NOT_FOUND, TW_LOCATE_PENDING};

pub(crate) fn open(seed: i64) -> Result<Locator, String> {
    let data = super::backend::data()?;
    let options = serde_json::json!({
        "seed": seed.to_string(),
        "worldgen_data": data.worldgen.to_string_lossy(),
        "structure_data": data.structure.to_string_lossy(),
    });
    Locator::new(&options.to_string())
}
