use std::sync::mpsc::{Receiver, TryRecvError};

use super::registry::{Id, client_spoof as setting};
use super::{roll, store};
use crate::platform::time::Instant;

const VANILLA: &str = "vanilla";

const DOWNLOAD_SHARE: (f32, f32) = (0.5, 0.85);

pub(crate) fn brand() -> String {
    let s = store();
    if !s.enabled(Id::ClientSpoof) {
        return VANILLA.to_owned();
    }
    let brand = s.text(setting::BRAND);
    let brand = brand.trim();
    if brand.is_empty() {
        VANILLA.to_owned()
    } else {
        brand.to_owned()
    }
}

pub(crate) struct FakeLoad {
    started: Instant,
    rolled: f32,
    total: Option<f32>,
    size: Option<Receiver<Option<u64>>>,
    full_mb: f32,
    download_share: f32,
    downloaded: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Due {
    pub(crate) downloaded: bool,
    pub(crate) loaded: bool,
}

pub(crate) fn fake_load(size: impl FnOnce() -> Option<Receiver<Option<u64>>>) -> Option<FakeLoad> {
    let s = store();
    if !s.enabled(Id::ClientSpoof) || !s.flag(setting::FAKE_PACKS) {
        return None;
    }
    let (lo, hi) = s.range(setting::LOAD_TIME);
    let rolled = roll(lo, hi);
    let size = if rolled > 0.0 && s.flag(setting::SCALE) {
        size()
    } else {
        None
    };
    Some(FakeLoad {
        started: Instant::now(),
        rolled,
        total: size.is_none().then_some(rolled),
        size,
        full_mb: s.num(setting::FULL_SIZE),
        download_share: roll(DOWNLOAD_SHARE.0, DOWNLOAD_SHARE.1),
        downloaded: false,
    })
}

impl FakeLoad {
    pub(crate) fn poll(&mut self) -> Due {
        self.poll_at(self.started.elapsed().as_secs_f32() * 1000.0)
    }

    fn poll_at(&mut self, elapsed: f32) -> Due {
        if self.total.is_none() {
            self.total = match self.size.as_ref().map(Receiver::try_recv) {
                Some(Ok(Some(bytes))) => Some(self.rolled * size_share(bytes, self.full_mb)),
                Some(Err(TryRecvError::Empty)) if elapsed < self.rolled => None,
                _ => Some(self.rolled),
            };
        }
        let Some(total) = self.total else {
            return Due {
                downloaded: false,
                loaded: false,
            };
        };
        let downloaded = !self.downloaded && elapsed >= total * self.download_share;
        self.downloaded |= downloaded;
        Due {
            downloaded,
            loaded: elapsed >= total,
        }
    }
}

fn size_share(bytes: u64, full_mb: f32) -> f32 {
    (bytes as f32 / (1024.0 * 1024.0) / full_mb).min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;
    const NOTHING: Due = Due {
        downloaded: false,
        loaded: false,
    };

    fn load(rolled: f32, size: Option<Receiver<Option<u64>>>) -> FakeLoad {
        FakeLoad {
            started: Instant::now(),
            rolled,
            total: size.is_none().then_some(rolled),
            size,
            full_mb: 50.0,
            download_share: 0.5,
            downloaded: false,
        }
    }

    #[test]
    fn ten_of_fifty_megabytes_is_a_fifth() {
        assert!((size_share(10 * MB, 50.0) - 0.2).abs() < 1e-6);
        assert_eq!(size_share(200 * MB, 50.0), 1.0);
    }

    #[test]
    fn each_reply_comes_due_once_and_in_order() {
        let mut l = load(1000.0, None);
        assert_eq!(l.poll_at(499.0), NOTHING);
        assert_eq!(
            l.poll_at(500.0),
            Due {
                downloaded: true,
                loaded: false
            }
        );
        assert_eq!(l.poll_at(600.0), NOTHING);
        assert_eq!(
            l.poll_at(1000.0),
            Due {
                downloaded: false,
                loaded: true
            }
        );
    }

    #[test]
    fn zero_is_instant() {
        assert_eq!(
            load(0.0, None).poll_at(0.0),
            Due {
                downloaded: true,
                loaded: true
            }
        );
    }

    #[test]
    fn a_late_size_holds_the_pack_no_longer_than_the_roll() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut l = load(1000.0, Some(rx));
        assert_eq!(l.poll_at(900.0), NOTHING);
        assert_eq!(
            l.poll_at(1000.0),
            Due {
                downloaded: true,
                loaded: true
            }
        );
        drop(tx);
    }

    #[test]
    fn a_known_size_scales_the_roll() {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(Some(10 * MB)).unwrap();
        let mut l = load(1000.0, Some(rx));
        assert!(!l.poll_at(190.0).loaded);
        assert!(l.poll_at(210.0).loaded);
    }
}
