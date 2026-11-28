use std::{io, sync::Mutex};

use azalea_protocol::connect::{ConnectionError, transport};

static PARKED: Mutex<Option<transport::HandshakeConn>> = Mutex::new(None);

pub(crate) fn park(connection: transport::HandshakeConn) {
    *PARKED.lock().unwrap() = Some(connection);

    transport::set_opener(Box::new(|_address| {
        Box::pin(async move {
            PARKED.lock().unwrap().take().ok_or_else(|| {
                ConnectionError::Io(io::Error::other(
                    "the parked transport was asked for a connection it had not been given; \
                     a connection is parked before azalea is started, and only once per join",
                ))
            })
        })
    }));
}

pub(crate) fn discard() {
    *PARKED.lock().unwrap() = None;
}
