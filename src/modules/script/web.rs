use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use mlua::{Error, Lua, Table, Value};
use serde_json::Value as Json;

use super::api::{Ctx, suggest};
use super::game::{Pending, game_fn};
use super::nbt::{self, JobResult};
use super::perm;
use crate::platform::time::Instant;

const MAX_RESPONSE: usize = 4 << 20;
const MAX_REQUEST: usize = 1 << 20;
const MAX_FLYING: usize = 4;
const MAX_PER_WINDOW: usize = 60;
const WINDOW: Duration = Duration::from_secs(60);
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_HOSTS: usize = 8;
const MAX_URL: usize = 2048;
const ANY_HOST: &str = "*";
const MAX_HEADERS: usize = 16;
const MAX_HEADER_VALUE: usize = 4096;

pub(super) type Answer = Result<(u16, Vec<u8>), String>;

fn valid_host(host: &str) -> bool {
    let label = |l: &str| {
        (1..=63).contains(&l.len())
            && l.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !l.starts_with('-')
            && !l.ends_with('-')
    };
    let last = host.rsplit('.').next().unwrap_or("");
    host.len() <= 253
        && host.contains('.')
        && host.split('.').all(label)
        && last.starts_with(|c: char| c.is_ascii_lowercase())
        && !matches!(last, "localhost" | "local")
}

pub(super) fn manifest_hosts(field: Option<&Json>, lists_web: bool) -> Result<Vec<String>, String> {
    let list = match field {
        None if lists_web => {
            return Err(
                "mod.json: the `web` permission needs `web_hosts`, the hosts it talks to".into(),
            );
        }
        None => return Ok(Vec::new()),
        Some(_) if !lists_web => {
            return Err("mod.json: `web_hosts` needs `web` in `permissions`".into());
        }
        Some(Json::Array(list)) => list,
        Some(_) => return Err("mod.json: `web_hosts` is a list of strings".into()),
    };
    if !(1..=MAX_HOSTS).contains(&list.len()) {
        return Err(format!(
            "mod.json: `web_hosts` lists 1 to {MAX_HOSTS} hosts"
        ));
    }
    let mut hosts: Vec<String> = Vec::new();
    for h in list {
        let Json::String(h) = h else {
            return Err("mod.json: `web_hosts` is a list of strings".into());
        };
        if h == ANY_HOST {
            if list.len() > 1 {
                return Err("mod.json: `*` in `web_hosts` is any host, so it stands alone".into());
            }
        } else if !valid_host(h) {
            return Err(format!(
                "mod.json: `{h}` is not a web host; write a lower-case name like `api.example.com`"
            ));
        }
        if !hosts.contains(h) {
            hosts.push(h.clone());
        }
    }
    Ok(hosts)
}

fn any_host(hosts: &[String]) -> bool {
    hosts.iter().any(|h| h == ANY_HOST)
}

fn host_of(url: &str) -> Result<&str, String> {
    if url.len() > MAX_URL {
        return Err(format!("the URL is over {MAX_URL} bytes"));
    }
    if !url.bytes().all(|b| (0x21..=0x7e).contains(&b)) {
        return Err("the URL holds a space or a non-ASCII character; percent-encode it".into());
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or("the URL must start with https://")?;
    Ok(rest.split(['/', '?', '#']).next().unwrap_or(""))
}

pub(super) fn granted(id: &str, hosts: &[String]) -> bool {
    !hosts.is_empty()
        && perm::with(perm::WEB, |set| {
            hosts.iter().all(|h| set.contains(&format!("{id} {h}")))
        })
}

pub(super) fn set_granted(id: &str, hosts: &[String], on: bool) {
    let prefix = format!("{id} ");
    perm::with(perm::WEB, |set| {
        let before = set.clone();
        set.retain(|e| !e.starts_with(&prefix));
        if on {
            set.extend(hosts.iter().map(|h| format!("{prefix}{h}")));
        }
        if *set != before {
            perm::store_id_set(&perm::PERMS[perm::WEB].slot, set);
            crate::log_info!(
                "mods",
                "web {} for {id}",
                if on {
                    hosts.join(", ")
                } else {
                    "revoked".into()
                }
            );
        }
    });
}

pub(super) fn notice(hosts: &[String]) -> String {
    if any_host(hosts) {
        return "WARNING: can contact ANY website. Anything it can see, your chat and coordinates included, can be \
                sent to it, and the site sees your IP address. If the mod follows links it finds in the world, \
                other players choose the site."
            .to_string();
    }
    format!(
        "Sends and receives web data. Anything it can see, your chat and coordinates included, can go to: {}",
        hosts.join(", ")
    )
}

#[derive(Default)]
struct Usage {
    flying: usize,
    sent: VecDeque<Instant>,
}

static USAGE: LazyLock<Mutex<HashMap<&'static str, Usage>>> = LazyLock::new(Mutex::default);

fn usage() -> MutexGuard<'static, HashMap<&'static str, Usage>> {
    USAGE.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Slot(&'static str);

impl Slot {
    fn take(id: &'static str) -> Result<Slot, String> {
        let mut all = usage();
        let u = all.entry(id).or_default();
        let now = Instant::now();
        while u
            .sent
            .front()
            .is_some_and(|&t| now.duration_since(t) >= WINDOW)
        {
            u.sent.pop_front();
        }
        if u.flying >= MAX_FLYING {
            return Err(format!("{MAX_FLYING} requests are already running"));
        }
        if u.sent.len() >= MAX_PER_WINDOW {
            return Err(format!(
                "over {MAX_PER_WINDOW} requests in {} s",
                WINDOW.as_secs()
            ));
        }
        u.flying += 1;
        u.sent.push_back(now);
        Ok(Slot(id))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(u) = usage().get_mut(self.0) {
            u.flying = u.flying.saturating_sub(1);
        }
    }
}

#[derive(Clone, Copy)]
struct Ticket {
    owner: usize,
    id: u64,
    generation: u64,
}

static ANSWERS: Mutex<Vec<(Ticket, Answer)>> = Mutex::new(Vec::new());

fn deliver(ticket: Ticket, answer: Answer) {
    if ticket.generation == nbt::generation() {
        ANSWERS
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((ticket, answer));
    }
}

pub(super) fn drain(out: &mut Vec<Pending>) {
    let generation = nbt::generation();
    let answers = std::mem::take(&mut *ANSWERS.lock().unwrap_or_else(PoisonError::into_inner));
    out.extend(
        answers
            .into_iter()
            .filter(|(t, _)| t.generation == generation)
            .map(|(t, a)| Pending::Job {
                owner: t.owner,
                id: t.id,
                generation: t.generation,
                result: Box::new(JobResult::Http(a)),
            }),
    );
}

pub(super) fn clear() {
    ANSWERS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}

struct Request {
    url: String,
    body: Option<Vec<u8>>,
    headers: Vec<(String, String)>,
    #[cfg(not(target_arch = "wasm32"))]
    any: bool,
}

const REFUSED: [&str; 21] = [
    "accept-charset",
    "accept-encoding",
    "connection",
    "content-length",
    "cookie",
    "cookie2",
    "date",
    "dnt",
    "expect",
    "host",
    "keep-alive",
    "origin",
    "referer",
    "set-cookie",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "user-agent",
    "via",
    "permissions-policy",
];

fn headers(opts: Option<Table>, what: &str) -> mlua::Result<Vec<(String, String)>> {
    let bad = |why: String| Error::runtime(format!("{what}: {why}"));
    let mut out = Vec::new();
    let Some(opts) = opts else { return Ok(out) };
    for pair in opts.pairs::<String, Value>() {
        let (key, value) = pair?;
        if key != "headers" {
            return Err(bad(format!(
                "unknown option `{key}`{}",
                suggest(&key, &["headers"])
            )));
        }
        let Value::Table(list) = value else {
            return Err(bad("`headers` is a table of strings".into()));
        };
        for pair in list.pairs::<String, String>() {
            let (name, value) = pair?;
            let lower = name.to_ascii_lowercase();
            let token = !name.is_empty()
                && name.len() <= 64
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if !token {
                return Err(bad(format!("`{name}` is not a header name")));
            }
            if REFUSED.contains(&lower.as_str())
                || ["proxy-", "sec-", "access-control-"]
                    .iter()
                    .any(|p| lower.starts_with(p))
            {
                return Err(bad(format!("the `{name}` header can't be set")));
            }
            if value.len() > MAX_HEADER_VALUE || !value.bytes().all(|b| (0x20..=0x7e).contains(&b))
            {
                return Err(bad(format!(
                    "`{name}` must be printable ASCII, at most {MAX_HEADER_VALUE} bytes"
                )));
            }
            out.push((lower, value));
        }
    }
    if out.len() > MAX_HEADERS {
        return Err(bad(format!("at most {MAX_HEADERS} headers")));
    }
    Ok(out)
}

fn ask(
    ctx: &Ctx,
    what: &str,
    url: String,
    body: Option<Vec<u8>>,
    opts: Option<Table>,
) -> mlua::Result<(Option<u64>, Option<String>)> {
    let (owner, mod_id) = ctx.caller(what)?;
    if !perm::declared(ctx, perm::WEB, mod_id) {
        return Err(perm::undeclared(what, perm::WEB));
    }
    let bad = |why: String| Error::runtime(format!("{what}: {why}"));
    let hosts = ctx.web_hosts(mod_id);
    let any = any_host(&hosts);
    if any {
        match host_of(&url) {
            Ok(host) if valid_host(host) => {}
            Ok(host) => return Ok((None, Some(format!("`{host}` is not a web host")))),
            Err(why) => return Ok((None, Some(why))),
        }
    } else {
        let host = host_of(&url).map_err(bad)?;
        if !hosts.iter().any(|h| h == host) {
            return Err(bad(format!("`{host}` is not in mod.json's `web_hosts`")));
        }
    }
    if body.as_ref().is_some_and(|b| b.len() > MAX_REQUEST) {
        return Err(bad(format!("the body is over {} MiB", MAX_REQUEST >> 20)));
    }
    let headers = headers(opts, what)?;
    if !granted(mod_id, &hosts) {
        return Ok((
            None,
            Some("the player has not allowed web requests for this mod".into()),
        ));
    }
    let slot = match Slot::take(mod_id) {
        Ok(slot) => slot,
        Err(why) => return Ok((None, Some(why))),
    };
    let id = ctx.jobs.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let ticket = Ticket {
        owner,
        id,
        generation: nbt::generation(),
    };
    let request = Request {
        url,
        body,
        headers,
        #[cfg(not(target_arch = "wasm32"))]
        any,
    };

    #[cfg(target_arch = "wasm32")]
    crate::platform::executor::spawn(async move {
        let answer = imp::fetch(request).await;
        drop(slot);
        deliver(ticket, answer);
    });
    #[cfg(not(target_arch = "wasm32"))]
    {
        let run = move || {
            let answer = imp::fetch(request);
            drop(slot);
            deliver(ticket, answer);
        };
        if let Err(e) = std::thread::Builder::new()
            .name("lua-http".to_string())
            .spawn(run)
        {
            return Ok((None, Some(format!("could not start the request: {e}"))));
        }
    }
    Ok((Some(id), None))
}

pub(super) fn table(lua: &Lua, ctx: &Arc<Ctx>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "get",
        game_fn(
            lua,
            ctx,
            "torch.http.get",
            |_, ctx, (url, opts): (mlua::String, Option<Table>)| {
                ask(ctx, "torch.http.get", url.to_string_lossy(), None, opts)
            },
        )?,
    )?;
    t.raw_set(
        "post",
        game_fn(
            lua,
            ctx,
            "torch.http.post",
            |_, ctx, (url, body, opts): (mlua::String, mlua::String, Option<Table>)| {
                let body = body.as_bytes().to_vec();
                ask(
                    ctx,
                    "torch.http.post",
                    url.to_string_lossy(),
                    Some(body),
                    opts,
                )
            },
        )?,
    )?;
    t.raw_set(
        "allowed",
        game_fn(lua, ctx, "torch.http.allowed", |_, ctx, ()| {
            let (_, mod_id) = ctx.caller("torch.http.allowed")?;
            Ok(granted(mod_id, &ctx.web_hosts(mod_id)))
        })?,
    )?;
    t.set_readonly(true);
    Ok(t)
}

fn too_large() -> String {
    format!("the response is over {} MiB", MAX_RESPONSE >> 20)
}

fn redirected(status: u16) -> String {
    format!("redirected (HTTP {status}), which is not followed")
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::io::Read;
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, ToSocketAddrs};
    use std::sync::{Arc, OnceLock};

    use reqwest::blocking::{Client, ClientBuilder};
    use reqwest::dns::{Addrs, Name, Resolve, Resolving};

    use super::{Answer, MAX_RESPONSE, Request, TIMEOUT, redirected, too_large};

    fn why(e: &dyn std::error::Error) -> String {
        let mut out = e.to_string();
        let mut source = e.source();
        while let Some(cause) = source {
            out.push_str(": ");
            out.push_str(&cause.to_string());
            source = cause.source();
        }
        out
    }

    fn build(with: impl FnOnce(ClientBuilder) -> ClientBuilder) -> Result<Client, String> {
        crate::install_crypto_provider();
        let base = Client::builder()
            .user_agent(crate::platform::http::USER_AGENT)
            .redirect(reqwest::redirect::Policy::none());
        with(base).build().map_err(|e| why(&e))
    }

    fn client(any: bool) -> Result<&'static Client, String> {
        static LISTED: OnceLock<Result<Client, String>> = OnceLock::new();
        static ANY: OnceLock<Result<Client, String>> = OnceLock::new();
        let client = if any {
            ANY.get_or_init(|| build(|b| b.no_proxy().dns_resolver(Arc::new(PublicOnly))))
        } else {
            LISTED.get_or_init(|| build(|b| b))
        };
        client.as_ref().map_err(Clone::clone)
    }

    struct PublicOnly;

    impl Resolve for PublicOnly {
        fn resolve(&self, name: Name) -> Resolving {
            Box::pin(async move {
                let found = tokio::task::spawn_blocking(move || {
                    (name.as_str(), 0)
                        .to_socket_addrs()
                        .map(|all| all.filter(|a| public(a.ip())).collect::<Vec<_>>())
                })
                .await??;
                if found.is_empty() {
                    return Err("the name has no public address".into());
                }
                Ok(Box::new(found.into_iter()) as Addrs)
            })
        }
    }

    pub(super) fn public(ip: IpAddr) -> bool {
        match ip {
            IpAddr::V4(ip) => public_v4(ip),
            IpAddr::V6(ip) => public_v6(ip),
        }
    }

    fn public_v4(ip: Ipv4Addr) -> bool {
        let [a, b, c, _] = ip.octets();
        !(a == 0
            || a >= 224
            || ip.is_private()
            || ip.is_loopback()
            || ip.is_link_local()
            || ip.is_documentation()
            || (a == 100 && b & 0xc0 == 64)
            || (a == 192 && b == 0 && c == 0)
            || (a == 198 && b & 0xfe == 18))
    }

    fn public_v6(ip: Ipv6Addr) -> bool {
        let s = ip.segments();
        let low = || Ipv4Addr::from(((u32::from(s[6])) << 16) | u32::from(s[7]));
        if ip.to_ipv4_mapped().is_some() || s[..6] == [0x64, 0xff9b, 0, 0, 0, 0] {
            return public_v4(low());
        }
        s[0] & 0xe000 == 0x2000
            && !(s[0] == 0x2001 && (s[1] < 0x200 || s[1] == 0xdb8))
            && s[0] != 0x2002
            && !(s[0] == 0x3fff && s[1] < 0x1000)
    }

    pub(super) fn fetch(r: Request) -> Answer {
        let client = client(r.any)?;
        let mut req = match r.body {
            Some(body) => client.post(&r.url).body(body),
            None => client.get(&r.url),
        };
        for (name, value) in r.headers {
            req = req.header(name, value);
        }
        let resp = req.timeout(TIMEOUT).send().map_err(|e| why(&e))?;
        let status = resp.status().as_u16();
        if (300..400).contains(&status) {
            return Err(redirected(status));
        }
        let mut body = Vec::new();
        resp.take(MAX_RESPONSE as u64 + 1)
            .read_to_end(&mut body)
            .map_err(|e| why(&e))?;
        if body.len() > MAX_RESPONSE {
            return Err(too_large());
        }
        Ok((status, body))
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{
        AbortController, AbortSignal, Headers, ReferrerPolicy, RequestCredentials, RequestInit,
        RequestRedirect,
    };

    use super::{Answer, MAX_RESPONSE, Request, TIMEOUT, redirected, too_large};

    fn why(e: JsValue) -> String {
        format!("{e:?}")
    }

    pub(super) async fn fetch(r: Request) -> Answer {
        let abort = AbortController::new().map_err(why)?;
        match crate::platform::time::timeout(TIMEOUT, run(r, abort.signal())).await {
            Ok(answer) => answer,
            Err(()) => {
                abort.abort();
                Err(format!("no answer within {} s", TIMEOUT.as_secs()))
            }
        }
    }

    async fn run(r: Request, signal: AbortSignal) -> Answer {
        let window = web_sys::window().ok_or("no window")?;
        let headers = Headers::new().map_err(why)?;
        for (name, value) in &r.headers {
            headers.set(name, value).map_err(why)?;
        }
        let init = RequestInit::new();
        init.set_headers(&headers);
        init.set_credentials(RequestCredentials::Omit);
        init.set_referrer_policy(ReferrerPolicy::NoReferrer);
        init.set_redirect(RequestRedirect::Error);
        init.set_signal(Some(&signal));
        if let Some(body) = &r.body {
            init.set_method("POST");
            init.set_body(&js_sys::Uint8Array::from(body.as_slice()));
        }
        let request = web_sys::Request::new_with_str_and_init(&r.url, &init).map_err(why)?;
        let resp: web_sys::Response = JsFuture::from(window.fetch_with_request(&request))
            .await
            .map_err(why)?
            .dyn_into()
            .map_err(why)?;
        let status = resp.status();
        if (300..400).contains(&status) {
            return Err(redirected(status));
        }
        let mut out: Vec<u8> = Vec::new();
        let Some(body) = resp.body() else {
            return Ok((status, out));
        };
        let reader: web_sys::ReadableStreamDefaultReader =
            body.get_reader().dyn_into().map_err(|e| why(e.into()))?;
        loop {
            let chunk = JsFuture::from(reader.read()).await.map_err(why)?;
            let get = |key: &str| js_sys::Reflect::get(&chunk, &JsValue::from_str(key));
            if get("done").map_err(why)?.as_bool().unwrap_or(false) {
                return Ok((status, out));
            }
            let bytes = js_sys::Uint8Array::new(&get("value").map_err(why)?);
            let at = out.len();
            if at + bytes.length() as usize > MAX_RESPONSE {
                let _ = reader.cancel();
                return Err(too_large());
            }
            out.resize(at + bytes.length() as usize, 0);
            bytes.copy_to(&mut out[at..]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{host_of, manifest_hosts, valid_host};

    #[test]
    fn any_host_stands_alone() {
        assert_eq!(
            manifest_hosts(Some(&serde_json::json!(["*"])), true).unwrap(),
            ["*"]
        );
        assert!(manifest_hosts(Some(&serde_json::json!(["*", "a.com"])), true).is_err());
        assert!(manifest_hosts(Some(&serde_json::json!(["*.a.com"])), true).is_err());
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn private_addresses_are_not_public() {
        for ip in [
            "1.1.1.1",
            "100.128.0.1",
            "2606:4700::1111",
            "::ffff:1.1.1.1",
            "64:ff9b::101:101",
        ] {
            assert!(super::imp::public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "0.0.0.0",
            "10.0.0.1",
            "100.64.0.1",
            "127.0.0.1",
            "169.254.169.254",
            "172.16.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::",
            "::1",
            "::ffff:c0a8:101",
            "64:ff9b::a00:1",
            "fe80::1",
            "fd00::1",
            "2002:a00:1::",
        ] {
            assert!(!super::imp::public(ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn only_dns_names_are_hosts() {
        assert!(valid_host("api.example.com"));
        assert!(valid_host("xn--nxasmq6b.example"));
        for bad in [
            "localhost",
            "a.localhost",
            "printer.local",
            "10.0.0.1",
            "0x7f.1",
            "[::1]",
            "*.example.com",
            "Example.com",
            "example.com.",
            "example.com:8080",
            "user@example.com",
            "-a.com",
            "",
        ] {
            assert!(!valid_host(bad), "{bad}");
        }
    }

    #[test]
    fn host_is_the_whole_authority() {
        assert_eq!(host_of("https://a.com/x?y"), Ok("a.com"));
        assert_eq!(host_of("https://a.com?y"), Ok("a.com"));
        for (url, host) in [
            ("https://a.com@b.com/", "a.com@b.com"),
            ("https://a.com\\@b.com/", "a.com\\@b.com"),
            ("https://a.com:80/", "a.com:80"),
            ("https:///a.com", ""),
        ] {
            assert_eq!(host_of(url), Ok(host));
            assert!(!valid_host(host));
        }
        assert!(host_of("http://a.com/").is_err());
        assert!(host_of("https://a.com/\n").is_err());
    }
}
