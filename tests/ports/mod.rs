use std::sync::{
    LazyLock,
    atomic::{AtomicU16, Ordering},
};

/// Returns a free port and never the same one twice in a process.
///
/// Do not bind port 0 and release it for the server: the system can give that port to another test first.
/// A client that connects before the server listens can even get it as its own port and connect to itself.
/// These ports are below the ephemeral range, and each process starts at a different one.
pub fn free_port() -> u16 {
    static NEXT: LazyLock<AtomicU16> = LazyLock::new(|| AtomicU16::new(20000 + (std::process::id() % 1000) as u16 * 10));
    loop {
        let port = NEXT.fetch_add(1, Ordering::Relaxed);
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}
