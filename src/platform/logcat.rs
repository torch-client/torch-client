use std::ffi::CString;

pub(crate) const DEBUG: i32 = 3;
pub(crate) const INFO: i32 = 4;
pub(crate) const WARN: i32 = 5;
pub(crate) const ERROR: i32 = 6;

struct LogFile {
    file: std::fs::File,
    dir: std::path::PathBuf,
    written: u64,
    start: std::time::Instant,
    last: String,
    repeats: u32,
}

static FILE: std::sync::Mutex<Option<LogFile>> = std::sync::Mutex::new(None);

const FILE_LIMIT: u64 = 4 << 20;

pub(crate) fn open_file() {
    let dir = crate::platform::storage::logs_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::remove_file(dir.join("previous.1.log"));
    let _ = std::fs::rename(dir.join("latest.1.log"), dir.join("previous.1.log"));
    let _ = std::fs::rename(dir.join("latest.log"), dir.join("previous.log"));
    let created = std::fs::File::create(dir.join("latest.log"));
    match created {
        Ok(file) => {
            *FILE.lock().unwrap_or_else(|e| e.into_inner()) = Some(LogFile {
                file,
                dir,
                written: 0,
                start: std::time::Instant::now(),
                last: String::new(),
                repeats: 0,
            });
        }
        Err(e) => log(WARN, &format!("logs/latest.log could not be created: {e}")),
    }
}

pub(crate) fn to_file(message: &str) {
    use std::io::Write as _;
    let mut guard = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(log) = guard.as_mut() else {
        return;
    };
    if message == log.last {
        log.repeats += 1;
        return;
    }
    let mut line = String::new();
    if log.repeats > 0 {
        line = format!("         (repeated {} more times)\n", log.repeats);
        log.repeats = 0;
    }
    message.clone_into(&mut log.last);
    line.push_str(&format!(
        "{:8.3} {message}\n",
        log.start.elapsed().as_secs_f32()
    ));
    if log.written + line.len() as u64 > FILE_LIMIT {
        if std::fs::rename(log.dir.join("latest.log"), log.dir.join("latest.1.log")).is_ok() {
            if let Ok(file) = std::fs::File::create(log.dir.join("latest.log")) {
                log.file = file;
                log.written = 0;
            }
        }
    }
    if log.file.write_all(line.as_bytes()).is_ok() {
        log.written += line.len() as u64;
    }
}

unsafe extern "C" {
    fn __android_log_write(
        prio: i32,
        tag: *const core::ffi::c_char,
        text: *const core::ffi::c_char,
    ) -> i32;
    fn pipe(fds: *mut i32) -> i32;
    fn dup2(old: i32, new: i32) -> i32;
}

pub(crate) fn write(message: &str) {
    log(INFO, message);
}

pub(crate) fn log(priority: i32, message: &str) {
    to_file(message);
    let text = match CString::new(message) {
        Ok(text) => text,
        Err(e) => {
            let up_to_nul = e.into_vec();
            let cut = up_to_nul.iter().position(|b| *b == 0).unwrap_or(0);
            match CString::new(&up_to_nul[..cut]) {
                Ok(text) => text,
                Err(_) => return,
            }
        }
    };
    let Ok(tag) = CString::new("torch-client") else {
        return;
    };
    unsafe { __android_log_write(priority, tag.as_ptr(), text.as_ptr()) };
}

pub(crate) fn redirect_stdio() {
    use std::io::BufRead;
    use std::sync::atomic::{AtomicBool, Ordering};

    static DONE: AtomicBool = AtomicBool::new(false);
    if DONE.swap(true, Ordering::SeqCst) {
        return;
    }

    let mut fds = [0i32; 2];
    if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
        log(WARN, "stdout could not be redirected to logcat");
        return;
    }
    let [read_fd, write_fd] = fds;
    unsafe {
        dup2(write_fd, 1);
        dup2(write_fd, 2);
    }

    std::thread::Builder::new()
        .name("logcat".to_owned())
        .spawn(move || {
            let pipe = unsafe { <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(read_fd) };
            let mut reader = std::io::BufReader::new(pipe);
            let mut line = Vec::new();
            while let Ok(read) = reader.read_until(b'\n', &mut line) {
                if read == 0 {
                    break;
                }
                let text = String::from_utf8_lossy(&line);
                write(text.trim_end());
                line.clear();
            }
        })
        .ok();
}
