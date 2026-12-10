use std::time::Duration;

use super::socket::{Frame, Socket};
use crate::log_debug;

#[cfg(not(target_arch = "wasm32"))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
#[cfg(target_arch = "wasm32")]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

const ICON_TIMEOUT: Duration = Duration::from_millis(1500);

const ICON_BYTES: usize = 64 * 64 * 4;

const REPLY_TIMEOUT: Duration = Duration::from_secs(3);

pub(crate) struct Status {
    pub lines: Vec<String>,
    pub online: i32,
    pub max: i32,
    pub version: String,
    pub icon: Option<Vec<u8>>,
    pub protocol: i32,
}

pub(crate) async fn status(url: &str) -> eyre::Result<Status> {
    let (motd, icon) = ask(url, "motd", true).await?;
    let data = motd
        .get("data")
        .ok_or_else(|| eyre::eyre!("the server's motd reply carried no data"))?;

    let lines = data
        .get("motd")
        .and_then(|m| m.as_array())
        .map(|lines| {
            lines
                .iter()
                .filter_map(|l| l.as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();

    let protocol = protocol(url).await;

    Ok(Status {
        lines,
        online: data.get("online").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        max: data.get("max").and_then(|v| v.as_i64()).unwrap_or(0) as i32,
        version: motd
            .get("vers")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned(),
        icon,
        protocol,
    })
}

pub(crate) async fn protocol(url: &str) -> i32 {
    match ask(url, "version", false).await {
        Ok((version, _)) => protocol_for(&version),
        Err(e) => {
            log_debug!("net", "eagler: no version query from {url}: {e}");
            azalea_protocol::packets::PROTOCOL_VERSION
        }
    }
}

fn spoken() -> impl Iterator<Item = i32> {
    #[cfg(feature = "multiversion")]
    {
        crate::protocol::version::selectable().map(|v| v.protocol)
    }
    #[cfg(not(feature = "multiversion"))]
    {
        std::iter::once(azalea_protocol::packets::PROTOCOL_VERSION)
    }
}

fn protocol_for(version: &serde_json::Value) -> i32 {
    let ours = azalea_protocol::packets::PROTOCOL_VERSION;
    let Some(data) = version.get("data") else {
        return ours;
    };

    let handshakes: Option<Vec<u16>> = data
        .get("handshakeVersions")
        .and_then(|v| v.as_array())
        .map(|list| {
            list.iter()
                .filter_map(|v| v.as_i64())
                .filter_map(|v| u16::try_from(v).ok())
                .collect()
        });
    let speaks_ours = handshakes.as_ref().is_none_or(|list| {
        list.iter()
            .any(|v| super::handshake::HANDSHAKE_VERSIONS.contains(v))
    });
    let takes_v5 = handshakes.as_ref().is_some_and(|list| list.contains(&5));

    let range = data.get("protocolVersions");
    let min = range.and_then(|r| r.get("min")).and_then(|v| v.as_i64());
    let max = range.and_then(|r| r.get("max")).and_then(|v| v.as_i64());

    let joined = match (min, max) {
        (Some(min), Some(max)) => {
            let ceiling = if max == -1 { i64::MAX } else { max };
            spoken()
                .find(|p| (min..=ceiling).contains(&i64::from(*p)))
                .or_else(|| spoken().find(|p| takes_v5 && i64::from(*p) >= min))
        }
        _ => Some(ours),
    };

    match joined {
        Some(protocol) if speaks_ours => protocol,
        _ => -1,
    }
}

async fn ask(
    url: &str,
    name: &str,
    want_icon: bool,
) -> eyre::Result<(serde_json::Value, Option<Vec<u8>>)> {
    let mut socket =
        match crate::platform::time::timeout(CONNECT_TIMEOUT, Socket::connect(url)).await {
            Ok(socket) => socket?,
            Err(()) => {
                return Err(eyre::eyre!(
                    "no websocket handshake from {url} within {} seconds",
                    CONNECT_TIMEOUT.as_secs()
                ));
            }
        };
    socket
        .send_text(format!("Accept: {}", name.to_uppercase()))
        .await?;

    let json = match crate::platform::time::timeout(REPLY_TIMEOUT, reply(&mut socket, url, name))
        .await
    {
        Ok(reply) => reply?,
        Err(()) => {
            return Err(eyre::eyre!(
                "{url} did not answer `{name}` within {} seconds. A server ignores a query type it \
             does not serve rather than refusing it, and holds the socket open; see REPLY_TIMEOUT.",
                REPLY_TIMEOUT.as_secs()
            ));
        }
    };

    let promised = json
        .get("data")
        .and_then(|data| data.get("icon"))
        .and_then(|icon| icon.as_bool())
        .unwrap_or(false);
    if !want_icon || !promised {
        return Ok((json, None));
    }

    let icon = match crate::platform::time::timeout(ICON_TIMEOUT, icon_frame(&mut socket)).await {
        Ok(Ok(icon)) => Some(icon),
        Ok(Err(e)) => {
            log_debug!("net", "eagler: no icon from {url}: {e}");
            None
        }
        Err(()) => {
            log_debug!("net", "eagler: {url} promised an icon and did not send one");
            None
        }
    };
    Ok((json, icon))
}

async fn icon_frame(socket: &mut Socket) -> eyre::Result<Vec<u8>> {
    loop {
        let Some(message) = socket.recv().await? else {
            eyre::bail!("the server closed the connection before sending the icon");
        };
        match message {
            Frame::Binary(payload) if payload.len() == ICON_BYTES => return Ok(payload),
            Frame::Binary(payload) => {
                return Err(eyre::eyre!(
                    "the icon frame was {} bytes, not the {ICON_BYTES} a 64x64 image is",
                    payload.len()
                ));
            }
            Frame::Close(_) => {
                return Err(eyre::eyre!(
                    "the server closed the connection before the icon"
                ));
            }
            Frame::Text(_) | Frame::Other => {}
        }
    }
}

async fn reply(socket: &mut Socket, url: &str, name: &str) -> eyre::Result<serde_json::Value> {
    let mut ignored = 0usize;
    loop {
        let Some(message) = socket.recv().await? else {
            eyre::bail!(
                "the server closed the connection without answering `{name}` (after {ignored} \
                 other frame(s))"
            );
        };
        match message {
            Frame::Text(text) => return Ok(serde_json::from_str(&text)?),
            Frame::Binary(payload) => {
                if let Ok(text) = std::str::from_utf8(&payload)
                    && let Ok(value) = serde_json::from_str(text)
                {
                    log_debug!(
                        "net",
                        "eagler: {url} answered `{name}` in a binary frame, not a text one"
                    );
                    return Ok(value);
                }
                ignored += 1;
            }
            Frame::Close(reason) => match reason {
                Some(reason) => {
                    return Err(eyre::eyre!(
                        "the server closed the connection without answering `{name}`: {reason}"
                    ));
                }
                None => {
                    return Err(eyre::eyre!(
                        "the server closed the connection without answering `{name}`"
                    ));
                }
            },
            Frame::Other => ignored += 1,
        }
    }
}
