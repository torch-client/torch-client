#[cfg(not(target_os = "android"))]
const KEPT: usize = 4000;

#[cfg(not(target_os = "android"))]
static RECENT: std::sync::Mutex<std::collections::VecDeque<String>> =
    std::sync::Mutex::new(std::collections::VecDeque::new());

pub(crate) const FILE_NAME: &str = "torch-client-log.txt";

pub(crate) const COPY_CHARS: usize = 60_000;

const ISSUE_URL_LOG_CHARS: usize = 6000;

const NEW_BUG_URL: &str =
    "https://github.com/torch-client/torch-client/issues/new?template=1-bug.yml";

#[cfg(not(target_os = "android"))]
pub(crate) fn push(line: &str) {
    let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    keep(&mut recent, line);
}

#[cfg(not(target_os = "android"))]
pub(crate) fn try_push(line: &str) {
    if let Ok(mut recent) = RECENT.try_lock() {
        keep(&mut recent, line);
    }
}

#[cfg(not(target_os = "android"))]
fn keep(recent: &mut std::collections::VecDeque<String>, line: &str) {
    if recent.len() == KEPT {
        recent.pop_front();
    }
    let secs = crate::platform::time::epoch().elapsed().as_secs_f32();
    recent.push_back(format!("{secs:8.3} {line}"));
}

pub(crate) fn full() -> String {
    let mut out = header();
    out.push('\n');
    out.push_str(&body());
    out
}

pub(crate) fn for_clipboard(full: &str) -> (String, usize, usize) {
    fit(full, COPY_CHARS, |s| s.chars().count())
}

pub(crate) fn issue_url(full: &str) -> String {
    let (logs, _, _) = fit(full, ISSUE_URL_LOG_CHARS, |s| encode(s).len());
    format!(
        "{NEW_BUG_URL}&platform={}&os={}&logs={}",
        encode(platform()),
        encode(&os()),
        encode(&logs),
    )
}

fn fit(full: &str, limit: usize, cost: impl Fn(&str) -> usize) -> (String, usize, usize) {
    let (head, body) = full.split_once("\n\n").unwrap_or(("", full));
    let lines: Vec<&str> = body.lines().collect();
    let whole = cost(full);
    if whole <= limit {
        return (full.to_owned(), lines.len(), lines.len());
    }
    let cut = "[older lines cut to fit; Save or Share has the whole log]";
    let mut used = cost(head) + cost(&format!("\n\n{cut}\n"));
    let mut kept = 0;
    for line in lines.iter().rev() {
        let c = cost(line) + cost("\n");
        if used + c > limit {
            break;
        }
        used += c;
        kept += 1;
    }
    let mut out = format!("{head}\n\n{cut}\n");
    for line in &lines[lines.len() - kept..] {
        out.push_str(line);
        out.push('\n');
    }
    (out, kept, lines.len())
}

fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn platform() -> &'static str {
    if cfg!(target_os = "android") {
        "Android"
    } else if cfg!(target_arch = "wasm32") {
        "Web (browser)"
    } else if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

fn os() -> String {
    #[cfg(target_os = "android")]
    if let Some(device) = crate::platform::gamefiles::device() {
        return device;
    }
    #[cfg(target_arch = "wasm32")]
    if let Some(agent) = web_sys::window().and_then(|w| w.navigator().user_agent().ok()) {
        return agent;
    }
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

fn header() -> String {
    let gpu =
        crate::diag::panic_report::adapter().unwrap_or_else(|| String::from("not created yet"));
    format!(
        "Torch Client {} ({})\nos : {}\ngpu: {gpu}\n",
        env!("CARGO_PKG_VERSION"),
        platform(),
        os(),
    )
}

#[cfg(target_os = "android")]
fn body() -> String {
    let dir = crate::platform::storage::dir().join("logs");
    let mut out = String::new();
    for name in ["latest.1.log", "latest.log"] {
        if let Ok(bytes) = std::fs::read(dir.join(name)) {
            out.push_str(&String::from_utf8_lossy(&bytes));
        }
    }
    out
}

#[cfg(not(target_os = "android"))]
fn body() -> String {
    let recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let mut out = String::new();
    for line in recent.iter() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_file(full: &str) -> std::io::Result<std::path::PathBuf> {
    let dir = crate::platform::storage::dir().join("logs");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(FILE_NAME);
    std::fs::write(&path, full)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_matches_uri_encode() {
        assert_eq!(encode("a b/c\n"), "a%20b%2Fc%0A");
        assert_eq!(encode("é"), "%C3%A9");
    }

    #[test]
    fn fit_keeps_the_header_and_the_newest_lines() {
        let full = format!("head\n\n{}\ntwo\nthree\n", "x".repeat(100));
        let full = full.as_str();
        let (all, kept, total) = fit(full, 1000, str::len);
        assert_eq!((all.as_str(), kept, total), (full, 3, 3));
        let (cut, kept, total) = fit(full, 75, str::len);
        assert_eq!((kept, total), (2, 3));
        assert!(cut.starts_with("head\n\n[older lines cut"));
        assert!(cut.ends_with("two\nthree\n"));
    }
}
