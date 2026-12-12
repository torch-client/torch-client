use std::{
    fmt::{self, Debug, Display},
    net::SocketAddr,
    str::FromStr,
};

use crate::{resolve::resolve_address_with_redirect, resolver::ResolveError};

pub trait ResolvableAddr: Debug + Clone {
    fn server_addr(self) -> Result<ServerAddr, ResolveError>;
    fn resolve(self) -> impl Future<Output = Result<ResolvedAddr, ResolveError>> + Send;
}
impl<T: TryInto<ServerAddr, Error = ServerAddrParseError> + Debug + Send + Clone> ResolvableAddr
    for T
{
    fn server_addr(self) -> Result<ServerAddr, ResolveError> {
        self.try_into()
            .map_err(|_| "failed to parse address".into())
    }

    async fn resolve(self) -> Result<ResolvedAddr, ResolveError> {
        ResolvedAddr::new(self.server_addr()?).await
    }
}

impl ResolvableAddr for &ResolvedAddr {
    fn server_addr(self) -> Result<ServerAddr, ResolveError> {
        Ok(self.server.clone())
    }

    async fn resolve(self) -> Result<ResolvedAddr, ResolveError> {
        Ok(self.clone())
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ServerAddr {
    pub host: String,
    pub port: u16,
}

#[derive(Debug)]
pub struct ServerAddrParseError;

impl FromStr for ServerAddr {
    type Err = ServerAddrParseError;

    fn from_str(string: &str) -> Result<Self, Self::Err> {
        if string.is_empty() {
            return Err(ServerAddrParseError);
        }
        let mut parts = string.split(':');
        let host = parts.next().ok_or(ServerAddrParseError)?.to_owned();
        let port = parts.next().unwrap_or("25565");
        let port = u16::from_str(port).ok().ok_or(ServerAddrParseError)?;
        Ok(ServerAddr { host, port })
    }
}
impl TryFrom<&str> for ServerAddr {
    type Error = ServerAddrParseError;

    fn try_from(string: &str) -> Result<Self, Self::Error> {
        ServerAddr::from_str(string)
    }
}
impl TryFrom<String> for ServerAddr {
    type Error = ServerAddrParseError;

    fn try_from(string: String) -> Result<Self, Self::Error> {
        ServerAddr::from_str(string.as_str())
    }
}

impl From<SocketAddr> for ServerAddr {
    fn from(addr: SocketAddr) -> Self {
        ServerAddr {
            host: addr.ip().to_string(),
            port: addr.port(),
        }
    }
}

impl Display for ServerAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

impl<'de> serde::Deserialize<'de> for ServerAddr {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let string = String::deserialize(deserializer)?;
        ServerAddr::from_str(string.as_str())
            .map_err(|_| serde::de::Error::custom("failed to parse address"))
    }
}

impl serde::Serialize for ServerAddr {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[derive(Clone, Debug)]
pub struct ResolvedAddr {
    pub server: ServerAddr,
    pub socket: SocketAddr,
    pub redirected_from: Option<ServerAddr>,
    pub intent_query: Vec<(String, String)>,
}

impl ResolvedAddr {
    pub async fn new(server: impl Into<ServerAddr>) -> Result<Self, ResolveError> {
        let server = server.into();
        let (socket, server, redirected_from) = resolve_address_with_redirect(&server).await?;
        Ok(Self {
            server,
            socket,
            redirected_from,
            intent_query: Vec::new(),
        })
    }

    pub fn handshake_hostname(&self) -> String {
        let mut host = self.server.host.clone();
        let mut pairs: Vec<(String, String)> = Vec::new();
        if let Some(original) = &self.redirected_from {
            pairs.push((
                "_o".to_string(),
                format!("{}:{}", original.host, original.port),
            ));
        }
        pairs.extend(self.intent_query.iter().cloned());
        if !pairs.is_empty() {
            host.push('?');
            for (i, (k, v)) in pairs.iter().enumerate() {
                if i > 0 {
                    host.push('&');
                }
                host.push_str(&escape_query(k));
                if !v.is_empty() {
                    host.push('=');
                    host.push_str(&escape_query(v));
                }
            }
        }
        host
    }

    pub fn handshake_hostname_for(&self, protocol: i32) -> String {
        if protocol < crate::packets::PROTOCOL_26_4 {
            return self.server.host.clone();
        }
        let full = self.handshake_hostname();
        if full.chars().count() <= 255 {
            full
        } else {
            self.server.host.clone()
        }
    }
}

fn escape_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn resolved(server: ServerAddr, redirected_from: Option<ServerAddr>) -> ResolvedAddr {
        ResolvedAddr {
            server,
            socket: SocketAddr::from((Ipv4Addr::LOCALHOST, 25565)),
            redirected_from,
            intent_query: Vec::new(),
        }
    }

    #[test]
    fn handshake_hostname_without_redirect_is_the_plain_host() {
        let addr = resolved(
            ServerAddr {
                host: "play.example.com".to_owned(),
                port: 25565,
            },
            None,
        );
        assert_eq!(addr.handshake_hostname(), "play.example.com");
    }

    #[test]
    fn handshake_hostname_with_redirect_appends_the_origin() {
        let addr = resolved(
            ServerAddr {
                host: "mc.example.net".to_owned(),
                port: 25577,
            },
            Some(ServerAddr {
                host: "play.example.com".to_owned(),
                port: 25565,
            }),
        );
        assert_eq!(
            addr.handshake_hostname(),
            "mc.example.net?_o=play.example.com%3A25565"
        );
    }

    #[test]
    fn handshake_hostname_for_gates_the_origin_below_26_4() {
        let addr = resolved(
            ServerAddr {
                host: "mc.example.net".to_owned(),
                port: 25577,
            },
            Some(ServerAddr {
                host: "play.example.com".to_owned(),
                port: 25565,
            }),
        );
        assert_eq!(
            addr.handshake_hostname_for(crate::packets::PROTOCOL_26_4),
            "mc.example.net?_o=play.example.com%3A25565"
        );
        assert_eq!(
            addr.handshake_hostname_for(crate::packets::PROTOCOL_26_4 - 1),
            "mc.example.net"
        );
    }

    #[test]
    fn handshake_hostname_for_drops_the_origin_past_255_chars() {
        let addr = resolved(
            ServerAddr {
                host: "a".repeat(250),
                port: 25577,
            },
            Some(ServerAddr {
                host: "b".repeat(10),
                port: 25565,
            }),
        );
        assert_eq!(
            addr.handshake_hostname_for(crate::packets::PROTOCOL_26_4),
            "a".repeat(250)
        );
    }

    #[test]
    fn handshake_hostname_for_keeps_the_origin_at_exactly_255_chars() {
        let addr = resolved(
            ServerAddr {
                host: "mc.example.net".to_owned(),
                port: 25577,
            },
            Some(ServerAddr {
                host: "c".repeat(229),
                port: 25565,
            }),
        );
        let hostname = addr.handshake_hostname_for(crate::packets::PROTOCOL_26_4);
        assert_eq!(hostname.chars().count(), 255);
        assert!(hostname.contains("?_o="));
    }
}
