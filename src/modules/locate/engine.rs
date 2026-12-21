#[cfg(singleplayer)]
pub use seeded::*;

#[cfg(not(singleplayer))]
mod none {
    use azalea_core::position::BlockPos;

    use crate::renderer::dimension::Dimension;
    use crate::session::SharedMutex;

    pub fn available() -> bool {
        false
    }

    pub(in crate::modules::locate) fn start(
        _: &SharedMutex,
        _: i64,
        _: String,
        _: Dimension,
        _: BlockPos,
    ) {
    }

    pub(in crate::modules::locate) fn tick(_: &SharedMutex) -> bool {
        false
    }

    pub(in crate::modules::locate) fn cancel() -> bool {
        false
    }

    pub(in crate::modules::locate) fn disconnected() {}
}

#[cfg(not(singleplayer))]
pub use none::*;

#[cfg(singleplayer)]
mod seeded {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
    use std::time::Duration;

    use azalea_core::position::BlockPos;

    use crate::modules::chat_math::{RED, say};
    use crate::renderer::dimension::Dimension;
    use crate::session::SharedMutex;
    use crate::singleplayer::locate::{self as lib, Locator};
    use crate::text::{GRAY, YELLOW};

    const BUSY_WAIT: Duration = Duration::from_secs(3);

    enum Phase {
        Opening,
        Searching(Arc<Locator>),
        Failed(String),
    }

    struct Job {
        id: u64,
        structure: String,
        origin: BlockPos,
        phase: Phase,
    }

    struct State {
        locator: Option<(i64, Arc<Locator>)>,
        job: Option<Job>,
        next_id: u64,
    }

    static STATE: Mutex<State> = Mutex::new(State {
        locator: None,
        job: None,
        next_id: 0,
    });

    fn state() -> MutexGuard<'static, State> {
        STATE.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn available() -> bool {
        lib::available()
    }

    fn dimension_code(d: Dimension) -> u32 {
        match d {
            Dimension::Overworld => 0,
            Dimension::Nether => 1,
            Dimension::End => 2,
        }
    }

    pub(in crate::modules::locate) fn start(
        shared: &SharedMutex,
        seed: i64,
        structure: String,
        dimension: Dimension,
        origin: BlockPos,
    ) {
        let mut st = state();
        if st.job.is_some() {
            return say(shared, RED, crate::lang::tr!("commands.locate.busy"));
        }
        if crate::util::wire_before_26_3() {
            say(shared, YELLOW, crate::lang::tr!("commands.locate.version"));
        }
        say(
            shared,
            GRAY,
            crate::lang::trf!("commands.locate.searching", structure),
        );
        st.next_id += 1;
        let id = st.next_id;
        st.job = Some(Job {
            id,
            structure: structure.clone(),
            origin,
            phase: Phase::Opening,
        });
        let kept = st
            .locator
            .as_ref()
            .filter(|(s, _)| *s == seed)
            .map(|(_, l)| Arc::clone(l));
        let old = if kept.is_none() {
            st.locator.take()
        } else {
            None
        };
        drop(st);
        let at = [origin.x, origin.y, origin.z];
        let code = dimension_code(dimension);
        let run = move || {
            drop(old);
            let locator = match kept {
                Some(l) => Ok(l),
                None => lib::open(seed).map(Arc::new),
            };
            let outcome = locator.and_then(|l| {
                let waited = crate::platform::time::Instant::now();
                while !l.start(&structure, code, at) {
                    if waited.elapsed() > BUSY_WAIT {
                        return Err("the locator is still busy".to_string());
                    }
                    std::thread::sleep(Duration::from_millis(50));
                }
                Ok(l)
            });
            let mut st = state();
            let Some(job) = st.job.as_mut().filter(|j| j.id == id) else {
                if let Ok(l) = &outcome {
                    l.cancel();
                    st.locator = Some((seed, Arc::clone(l)));
                }
                return;
            };
            match outcome {
                Ok(l) => {
                    job.phase = Phase::Searching(Arc::clone(&l));
                    st.locator = Some((seed, l));
                }
                Err(e) => job.phase = Phase::Failed(e),
            }
        };
        #[cfg(target_arch = "wasm32")]
        run();
        #[cfg(not(target_arch = "wasm32"))]
        if std::thread::Builder::new()
            .name("locate-open".into())
            .spawn(run)
            .is_err()
        {
            state().job = None;
            say(shared, RED, crate::lang::tr!("commands.locate.no_thread"));
        }
    }

    pub(in crate::modules::locate) fn tick(shared: &SharedMutex) -> bool {
        let mut st = state();
        let Some(job) = st.job.as_ref() else {
            return false;
        };
        let (code, found) = match &job.phase {
            Phase::Opening => return true,
            Phase::Failed(e) => {
                let e = e.clone();
                st.job = None;
                drop(st);
                crate::log_warn!("locate", "{e}");
                say(shared, RED, crate::lang::trf!("commands.locate.failed", e));
                return false;
            }
            Phase::Searching(l) => {
                let (code, found) = l.poll();
                if code == -1 {
                    let e = l.error();
                    st.job = None;
                    st.locator = None;
                    drop(st);
                    crate::log_warn!("locate", "{e}");
                    say(shared, RED, crate::lang::trf!("commands.locate.failed", e));
                    return false;
                }
                (code, found)
            }
        };
        if code == lib::TW_LOCATE_PENDING {
            return true;
        }
        let Some(job) = st.job.take() else {
            return false;
        };
        drop(st);
        crate::log_info!(
            "locate",
            "{}: code {code}, {} chunks checked",
            job.structure,
            found.chunks_checked
        );
        if code == lib::TW_LOCATE_FOUND {
            let dx = f64::from(found.x - job.origin.x);
            let dz = f64::from(found.z - job.origin.z);
            let distance = dx.hypot(dz).floor() as i64;
            let head = crate::lang::trf!("commands.locate.located", job.structure);
            let tail = crate::lang::trf!("commands.locate.away", distance);
            super::super::located_with(
                shared,
                head,
                [found.x, found.y, found.z],
                false,
                Some(tail),
            );
        } else if code == lib::TW_LOCATE_NOT_FOUND {
            say(
                shared,
                RED,
                crate::lang::trf!("commands.locate.not_found", job.structure),
            );
        }
        false
    }

    pub(in crate::modules::locate) fn cancel() -> bool {
        let mut st = state();
        let Some(job) = st.job.take() else {
            return false;
        };
        if let Phase::Searching(l) = &job.phase {
            l.cancel();
        }
        true
    }

    pub(in crate::modules::locate) fn disconnected() {
        cancel();
        #[cfg(target_arch = "wasm32")]
        {
            let old = state().locator.take();
            drop(old);
        }
    }
}
