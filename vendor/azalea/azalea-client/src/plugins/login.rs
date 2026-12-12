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
                            // RSA servers expect encryption immediately
                            // after the key packet.
                            LoginKeys::Rsa(secret) => net_conn.set_encryption_key(secret),
                            // X25519 encryption is only enabled when the
                            // server sends apply_options/login_finished.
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

/// The keys negotiated with the server, in whichever login mode is active.
pub enum LoginKeys {
    /// Pre-26.4 RSA: the shared secret, used as both AES key and IV.
    Rsa([u8; 16]),
    /// 26.4 X25519: held pending until the server applies its options.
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

            let mut attempts: usize = 1;

            #[cfg(not(target_arch = "wasm32"))]
            let proxy = proxy.map(Proxy::into);
            #[cfg(target_arch = "wasm32")]
            let proxy: Option<azalea_auth::HttpProxy> = {
                let _ = proxy;
                None
            };

            while let Err(err) = {
                let proxy = proxy.clone();

                crate::compat(async {
                    account
                        .join(&packet.server_key, &secret, &packet.server_id, proxy)
                        .await
                })
                .await
            } {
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

        let mut attempts: usize = 1;

        #[cfg(not(target_arch = "wasm32"))]
        let proxy = proxy.map(Proxy::into);
        #[cfg(target_arch = "wasm32")]
        let proxy: Option<azalea_auth::HttpProxy> = {
            let _ = proxy;
            None
        };

        while let Err(err) = {
            let proxy = proxy.clone();

            crate::compat(async { account.join_with_server_id_hash(keys.join_digest(), proxy).await })
                .await
        } {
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
