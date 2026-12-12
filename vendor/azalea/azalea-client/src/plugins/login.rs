use std::sync::atomic::Ordering;

#[cfg(feature = "online-mode")]
use azalea_auth::sessionserver::ClientSessionServerError;
use azalea_auth::key_exchange::{KeyResponse, ServerKey, respond_to_key_packet};
use azalea_protocol::{
    connect::Proxy,
    packets::{
        RSA_LOGIN,
        login::{ClientboundKey, ServerboundCustomQueryAnswer, ServerboundKey},
    },
};
use bevy_app::prelude::*;
use bevy_ecs::prelude::*;
use bevy_tasks::{IoTaskPool, Task, futures_lite::future};
use thiserror::Error;
use tracing::{debug, error, trace, warn};

use super::{
    connection::RawConnection,
    packet::login::{ReceiveCustomQueryEvent, ReceiveKeyEvent, SendLoginPacketEvent},
};
use crate::{account::Account, join::ConnectOpts};

pub struct LoginPlugin;
impl Plugin for LoginPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(handle_receive_key_event)
            .add_systems(Update, (poll_auth_task, reply_to_custom_queries));
    }
}

fn handle_receive_key_event(
    receive_key: On<ReceiveKeyEvent>,
    mut commands: Commands,
    query: Query<&ConnectOpts>,
) {
    let task_pool = IoTaskPool::get();

    let account = receive_key.account.clone();
    let packet = receive_key.packet.clone();
    let client = receive_key.entity;

    let connect_opts = if let Ok(opts) = query.get(client) {
        opts.sessionserver_proxy.clone()
    } else {
        warn!("ConnectOpts component missing on a client ({client}) that got ReceiveKeyEvent");
        None
    };

    let task = task_pool.spawn(async { auth_with_account(account, packet, connect_opts).await });
    commands.entity(client).insert(AuthTask(task));
}

#[derive(Component)]
pub struct IsAuthenticated;

pub fn poll_auth_task(
    mut commands: Commands,
    mut query: Query<(Entity, &mut AuthTask, &mut RawConnection)>,
) {
    for (entity, mut auth_task, mut raw_conn) in query.iter_mut() {
        if let Some(poll_res) = future::block_on(future::poll_once(&mut auth_task.0)) {
            debug!("Finished auth");
            commands
                .entity(entity)
                .remove::<AuthTask>()
                .insert(IsAuthenticated);
            match poll_res {
                Ok((packet, keys)) => {
                    if let Err(e) = raw_conn.write(packet) {
                        error!("Error sending key packet: {e:?}");
                    }
                    if let Some(net_conn) = raw_conn.net_conn() {
                        match keys {
                            LoginKeys::Rsa(secret) => net_conn.set_encryption_key(secret),
                            LoginKeys::X25519(keys) => net_conn.set_pending_keys(keys),
                        }
                    }
                }
                Err(err) => {
                    error!("Error during authentication: {err:?}");
                }
            }
        }
    }
}

pub enum LoginKeys {
    Rsa([u8; 16]),
    X25519(KeyResponse),
}

#[derive(Component)]
pub struct AuthTask(Task<Result<(ServerboundKey, LoginKeys), AuthWithAccountError>>);

#[derive(Debug, Error)]
pub enum AuthWithAccountError {
    #[error("Failed to negotiate the login key: {0}")]
    KeyExchange(#[from] azalea_auth::key_exchange::KeyExchangeError),
    #[error("Failed to encrypt the RSA login secret: {0}")]
    RsaEncrypt(String),
    #[cfg(feature = "online-mode")]
    #[error("{0}")]
    SessionServer(#[from] ClientSessionServerError),
    #[cfg(feature = "online-mode")]
    #[error("Couldn't refresh access token: {0}")]
    Auth(#[from] azalea_auth::AuthError),
}

#[cfg(feature = "online-mode")]
enum SessionJoin<'a> {
    Rsa {
        public_key: &'a [u8],
        private_key: &'a [u8; 16],
        server_id: &'a str,
    },
    ByServerIdHash { server_id_hash: &'a str },
}

#[cfg(feature = "online-mode")]
async fn join_with_retries(
    account: &Account,
    proxy: Option<azalea_auth::HttpProxy>,
    call: SessionJoin<'_>,
) -> Result<(), AuthWithAccountError> {
    let mut attempts: usize = 1;
    loop {
        let result = match &call {
            SessionJoin::Rsa {
                public_key,
                private_key,
                server_id,
            } => {
                crate::compat(account.join(*public_key, *private_key, *server_id, proxy.clone()))
                    .await
            }
            SessionJoin::ByServerIdHash { server_id_hash } => {
                crate::compat(account.join_with_server_id_hash(*server_id_hash, proxy.clone()))
                    .await
            }
        };
        match result {
            Ok(()) => return Ok(()),
            Err(err) => {
                if attempts >= 2 {
                    return Err(err.into());
                }
                if matches!(
                    err,
                    ClientSessionServerError::InvalidSession
                        | ClientSessionServerError::ForbiddenOperation
                ) {
                    crate::compat(account.refresh()).await?;
                } else {
                    return Err(err.into());
                }
                attempts += 1;
            }
        }
    }
}

pub async fn auth_with_account(
    account: Account,
    packet: ClientboundKey,
    proxy: Option<Proxy>,
) -> Result<(ServerboundKey, LoginKeys), AuthWithAccountError> {
    if RSA_LOGIN.load(Ordering::Relaxed) {
        let encrypted = azalea_crypto::encrypt(&packet.server_key, &packet.challenge)
            .map_err(AuthWithAccountError::RsaEncrypt)?;
        let secret = encrypted.secret_key;
        let key_packet = ServerboundKey {
            client_key: encrypted.encrypted_public_key,
            signature: [0; 32],
            encrypted_challenge: encrypted.encrypted_challenge,
        };

        #[cfg(not(feature = "online-mode"))]
        let _ = proxy;

        #[cfg(feature = "online-mode")]
        if packet.should_authenticate {
            if account.access_token().is_none() {
                return Ok((key_packet, LoginKeys::Rsa(secret)));
            };

            #[cfg(not(target_arch = "wasm32"))]
            let proxy = proxy.map(Proxy::into);
            #[cfg(target_arch = "wasm32")]
            let proxy: Option<azalea_auth::HttpProxy> = {
                let _ = proxy;
                None
            };

            join_with_retries(
                &account,
                proxy,
                SessionJoin::Rsa {
                    public_key: &packet.server_key,
                    private_key: &secret,
                    server_id: &packet.server_id,
                },
            )
            .await?;
        }

        return Ok((key_packet, LoginKeys::Rsa(secret)));
    }

    let keys = respond_to_key_packet(
        &ServerKey {
            salt: packet.salt,
            server_id: &packet.server_id,
            server_key: &packet.server_key,
            should_authenticate: packet.should_authenticate,
        },
        account.username(),
        azalea_protocol::packets::PROTOCOL_VERSION,
    )?;
    let key_packet = ServerboundKey {
        client_key: keys.client_key().to_vec(),
        signature: *keys.signature(),
        encrypted_challenge: Vec::new(),
    };

    #[cfg(not(feature = "online-mode"))]
    let _ = (proxy, &keys);

    #[cfg(feature = "online-mode")]
    if packet.should_authenticate {
        if account.access_token().is_none() {
            return Ok((key_packet, LoginKeys::X25519(keys)));
        };

        #[cfg(not(target_arch = "wasm32"))]
        let proxy = proxy.map(Proxy::into);
        #[cfg(target_arch = "wasm32")]
        let proxy: Option<azalea_auth::HttpProxy> = {
            let _ = proxy;
            None
        };

        join_with_retries(
            &account,
            proxy,
            SessionJoin::ByServerIdHash {
                server_id_hash: keys.join_digest(),
            },
        )
        .await?;
    }

    Ok((key_packet, LoginKeys::X25519(keys)))
}

pub fn reply_to_custom_queries(
    mut commands: Commands,
    mut events: MessageReader<ReceiveCustomQueryEvent>,
) {
    for event in events.read() {
        trace!("Maybe replying to custom query: {event:?}");
        if event.disabled {
            continue;
        }

        commands.trigger(SendLoginPacketEvent::new(
            event.entity,
            ServerboundCustomQueryAnswer {
                transaction_id: event.packet.transaction_id,
                data: None,
            },
        ));
    }
}
