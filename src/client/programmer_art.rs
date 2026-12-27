use parking_lot::Mutex;

use super::assets::{self, Failure};
use super::language;

pub(crate) const FILE: &str = "Programmer Art.zip";

const OBJECT: &str = "minecraft/resourcepacks/programmer_art.zip";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fetch {
    Idle,
    Fetching,
    Saved,
    Failed,
}

static FETCH: Mutex<Fetch> = Mutex::new(Fetch::Idle);

pub(crate) fn fetch() -> Fetch {
    *FETCH.lock()
}

pub(crate) fn take_saved() -> bool {
    let mut fetch = FETCH.lock();
    let saved = *fetch == Fetch::Saved;
    if saved {
        *fetch = Fetch::Idle;
    }
    saved
}

pub(crate) fn start() {
    {
        let mut fetch = FETCH.lock();
        if *fetch == Fetch::Fetching {
            return;
        }
        *fetch = Fetch::Fetching;
    }
    language::spawn("programmer_art", || async {
        let state = match download().await {
            Ok(()) => Fetch::Saved,
            Err(e) => {
                crate::log_warn!("programmer_art", "{}", e.detail);
                Fetch::Failed
            }
        };
        *FETCH.lock() = state;
    });
}

async fn download() -> Result<(), Failure> {
    let index = language::fetch_index().await?;
    let (hash, _) = assets::index_object(&index, OBJECT)
        .ok_or_else(|| Failure::plain("The asset index lists no Programmer Art"))?;
    let bytes = assets::get_whole_object(&hash).await?;
    crate::resourcepacks::install(FILE, &bytes)
        .map_err(|e| Failure::new("Could not save Programmer Art", e))
}
