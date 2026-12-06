use axum::extract::ws::{Message, WebSocket};
use model::{ClientMessage, PROTOCOL_VERSION, ServerMessage};
use tokio::sync::broadcast::error::RecvError;

use crate::core::CoreHandle;

async fn send(socket: &mut WebSocket, message: &ServerMessage) -> bool {
    match serde_json::to_string(message) {
        Ok(text) => socket.send(Message::text(text)).await.is_ok(),
        Err(error) => {
            tracing::error!(%error, "could not serialize a websocket message");
            true
        }
    }
}

pub async fn session(mut socket: WebSocket, core: CoreHandle) {
    let connection = core.open_connection();
    let mut states = core.subscribe_state();
    let mut meters = core.subscribe_meters();
    let current = core.state();
    let hello = ServerMessage::Hello { protocol: PROTOCOL_VERSION, product: current.product.clone() };
    if !send(&mut socket, &hello).await {
        return;
    }
    let mut last_revision = current.revision;
    if !send(&mut socket, &ServerMessage::State { state: (*current).clone() }).await {
        return;
    }

    loop {
        tokio::select! {
            changed = states.recv() => {
                let state = match changed {
                    Ok(state) => state,
                    // Missed some changes: the latest state replaces all of them.
                    Err(RecvError::Lagged(_)) => core.state(),
                    Err(RecvError::Closed) => return,
                };
                if state.revision > last_revision {
                    last_revision = state.revision;
                    if !send(&mut socket, &ServerMessage::State { state: (*state).clone() }).await {
                        return;
                    }
                }
            }
            levels = meters.recv() => match levels {
                Ok(levels) => {
                    if !send(&mut socket, &ServerMessage::Meters { meters: (*levels).clone() }).await {
                        return;
                    }
                }
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => return,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    let reply = match serde_json::from_str::<ClientMessage>(&text) {
                        Ok(ClientMessage::Command { id, command }) => match core.execute_as(Some(connection.id), command).await {
                            Ok(()) => ServerMessage::Result { id, ok: true, error: None },
                            Err(error) => ServerMessage::Result { id, ok: false, error: Some(error) },
                        },
                        Err(error) => ServerMessage::Result {
                            id: String::new(),
                            ok: false,
                            error: Some(format!("invalid message: {error}")),
                        },
                    };
                    if !send(&mut socket, &reply).await {
                        return;
                    }
                }
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}
