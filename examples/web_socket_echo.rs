use asp_dot_rust::{ApplicationBuilder, configuration::WebSocketOptions, http_context::WebSocket};
use http::StatusCode;
use std::{io, time::Duration};

#[tokio::main]
async fn main() {
    let mut app = ApplicationBuilder::new("Echo").build();
    app.use_web_sockets_with_options(WebSocketOptions {
        keep_alive_interval: Duration::from_secs(120),
        ..Default::default()
    });
    app.map("/ws", async |ctx| {
        let mut manager = ctx.web_sockets();
        if !manager.is_web_socket_request() {
            ctx.response.status_code = StatusCode::BAD_REQUEST;
            return;
        }
        match manager.accept_web_socket_async().await {
            Ok(socket) => {
                if let Err(error) = echo(socket).await {
                    eprintln!("WebSocket echo failed: {error}");
                }
            }
            Err(_) => ctx.response.status_code = StatusCode::INTERNAL_SERVER_ERROR,
        }
    });
    app.run().await;
}

async fn echo(mut socket: WebSocket) -> io::Result<()> {
    while let Some(message) = socket.receive_async().await? {
        // The transport has already acknowledged the peer's Close frame.
        if message.is_close() {
            break;
        }
        socket.send_async(message).await?;
    }
    Ok(())
}
