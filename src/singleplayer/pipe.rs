use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use azalea_protocol::connect::{Connection, transport};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc::UnboundedReceiver;
#[cfg(not(target_arch = "wasm32"))]
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use super::library::World;

#[cfg(not(target_arch = "wasm32"))]
const READ_WAIT_MS: u32 = 50;
#[cfg(not(target_arch = "wasm32"))]
const READ_CHUNK: usize = 64 * 1024;

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn connect(world: Arc<World>) -> Result<transport::HandshakeConn, String> {
    let (to_client, incoming) = unbounded_channel();
    let reader = Arc::clone(&world);
    std::thread::Builder::new()
        .name("world pipe".into())
        .spawn(move || pump(&reader, &to_client))
        .map_err(|e| format!("could not start the world pipe thread: {e}"))?;
    Ok(wrap(world, incoming))
}

#[cfg(target_arch = "wasm32")]
pub(super) fn connect(world: Arc<World>) -> Result<transport::HandshakeConn, String> {
    let incoming = world
        .take_incoming()
        .ok_or_else(|| "the world's connection was taken already".to_owned())?;
    Ok(wrap(world, incoming))
}

fn wrap(world: Arc<World>, incoming: UnboundedReceiver<Vec<u8>>) -> transport::HandshakeConn {
    Connection::wrap_stream(Pipe {
        world,
        incoming,
        pending: Vec::new(),
        taken: 0,
        closed: false,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn pump(world: &World, to_client: &UnboundedSender<Vec<u8>>) {
    let mut buf = vec![0u8; READ_CHUNK];
    while !to_client.is_closed() {
        match world.read(&mut buf, READ_WAIT_MS) {
            Some(0) => {}
            Some(n) => {
                if to_client.send(buf[..n].to_vec()).is_err() {
                    return;
                }
            }
            None => {
                crate::log_info!("worlds", "the world closed its connection");
                return;
            }
        }
    }
}

struct Pipe {
    world: Arc<World>,
    incoming: UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
    taken: usize,
    closed: bool,
}

impl AsyncRead for Pipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let me = &mut *self;
        if me.taken == me.pending.len() {
            if me.closed {
                return Poll::Ready(Ok(()));
            }
            match me.incoming.poll_recv(cx) {
                Poll::Ready(Some(chunk)) => {
                    me.pending = chunk;
                    me.taken = 0;
                }
                Poll::Ready(None) => {
                    me.closed = true;
                    return Poll::Ready(Ok(()));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
        let n = buf.remaining().min(me.pending.len() - me.taken);
        buf.put_slice(&me.pending[me.taken..me.taken + n]);
        me.taken += n;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Pipe {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if self.world.write(buf) {
            Poll::Ready(Ok(buf.len()))
        } else {
            Poll::Ready(Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the local world is closed",
            )))
        }
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.closed = true;
        Poll::Ready(Ok(()))
    }
}
