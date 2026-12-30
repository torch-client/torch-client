use std::sync::Mutex;

use crate::util::lead::Track;
pub(in crate::modules) use crate::util::lead::{Path, forecast, in_web};

static TRACKS: Mutex<Vec<(Track, i64)>> = Mutex::new(Vec::new());

pub(in crate::modules) fn track(id: i32, feet: [f64; 3]) -> Track {
    let now = crate::client::tracking::client_ticks();
    let mut list = TRACKS.lock().unwrap();
    list.retain(|&(_, at)| now - at <= 1);
    match list.iter_mut().find(|(t, _)| t.id == id) {
        Some((t, at)) => {
            if *at == now - 1 {
                *t = t.then(feet);
            } else if *at != now {
                *t = Track::new(id, feet);
            }
            *at = now;
            *t
        }
        None => {
            let t = Track::new(id, feet);
            list.push((t, now));
            t
        }
    }
}
