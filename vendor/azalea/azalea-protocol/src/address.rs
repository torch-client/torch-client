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
    /// Effective server to connect to: the SRV redirect target when an SRV
    /// lookup redirected the connection, otherwise the address as given.
    pub server: ServerAddr,
    pub socket: SocketAddr,
    /// Original address the user asked for, if an SRV lookup redirected the
    /// connection to a different domain. `None` for direct connections.
    pub redirected_from: Option<ServerAddr>,
}

impl ResolvedAddr {
    pub async fn new(server: impl Into<ServerAddr>) -> Result<Self, ResolveError> {
        let server = server.into();
        let (socket, server, redirected_from) = resolve_address_with_redirect(&server).await?;
        Ok(Self {
            server,
            socket,
            redirected_from,
        })
    }

    /// Hostname to put in the handshake (intention) packet.
    ///
    /// Since 26.4, when an SRV redirect was followed the resolved domain is
    /// the primary host and the original `host:port` is carried as the `_o`
    /// property: `<resolved>?_o=<original host>:<original port>`. The
    /// intention packet's port field is separate and is [`Self::server`]'s
    /// (resolved) port. Without a redirect this is just the host.
    pub fn handshake_hostname(&self) -> String {
        match &self.redirected_from {
            Some(original) => {
                format!("{}?_o={}:{}", self.server.host, original.host, original.port)
            }
            None => self.server.host.clone(),
        }
    }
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
            "mc.example.net?_o=play.example.com:25565"
        );
    }
}
