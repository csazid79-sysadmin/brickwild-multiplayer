use serde::Serialize;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use steamworks::{
    Client, GameLobbyJoinRequested, LobbyChatUpdate, LobbyId, LobbyType, P2PSessionRequest,
    SendType,
};
use tauri::{AppHandle, Emitter, Manager, State};

struct SteamCtx {
    client: Client,
    lobby: Mutex<Option<LobbyId>>,
}

struct AppState {
    steam: Option<Arc<SteamCtx>>,
    init_error: Option<String>,
}

#[derive(Serialize, Clone)]
struct SteamStatus {
    available: bool,
    steam_id: Option<String>,
    name: Option<String>,
    lobby_id: Option<String>,
    error: Option<String>,
}

#[derive(Serialize, Clone)]
struct MemberInfo {
    id: String,
    name: String,
    is_self: bool,
}

#[derive(Serialize, Clone)]
struct PacketPayload {
    from: String,
    data: String,
}

fn collect_members(ctx: &SteamCtx, lobby_id: LobbyId) -> Vec<MemberInfo> {
    let my_id = ctx.client.user().steam_id();
    let friends = ctx.client.friends();
    ctx.client
        .matchmaking()
        .lobby_members(lobby_id)
        .into_iter()
        .map(|id| {
            let is_self = id == my_id;
            let name = if is_self {
                friends.name()
            } else {
                friends.get_friend(id).name()
            };
            MemberInfo {
                id: id.raw().to_string(),
                name,
                is_self,
            }
        })
        .collect()
}

#[tauri::command]
fn steam_status(state: State<AppState>) -> SteamStatus {
    match &state.steam {
        Some(ctx) => {
            let lobby_id = ctx.lobby.lock().ok().and_then(|g| *g).map(|l| l.raw().to_string());
            SteamStatus {
                available: true,
                steam_id: Some(ctx.client.user().steam_id().raw().to_string()),
                name: Some(ctx.client.friends().name()),
                lobby_id,
                error: None,
            }
        }
        None => SteamStatus {
            available: false,
            steam_id: None,
            name: None,
            lobby_id: None,
            error: state.init_error.clone(),
        },
    }
}

#[tauri::command]
async fn steam_create_lobby(
    public: bool,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<String, String> {
    let ctx = state
        .steam
        .as_ref()
        .ok_or_else(|| "Steam is not initialized".to_string())?
        .clone();

    let (tx, rx) = mpsc::channel();
    let ty = if public {
        LobbyType::Public
    } else {
        LobbyType::FriendsOnly
    };

    ctx.client.matchmaking().create_lobby(ty, 8, move |res| {
        let _ = tx.send(res.map_err(|e| format!("Failed to create lobby: {:?}", e)));
    });

    let lobby_id = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(|_| "Timed out waiting for Steam lobby creation".to_string())?
    })
    .await
    .map_err(|e| format!("Task error: {}", e))??;

    if let Ok(mut guard) = ctx.lobby.lock() {
        *guard = Some(lobby_id);
    }
    let members = collect_members(&ctx, lobby_id);
    let _ = app.emit("steam-lobby-members", members);
    Ok(lobby_id.raw().to_string())
}

#[tauri::command]
async fn steam_join_lobby(
    lobby_id: String,
    state: State<'_, AppState>,
    app: AppHandle,
) -> Result<String, String> {
    let ctx = state
        .steam
        .as_ref()
        .ok_or_else(|| "Steam is not initialized".to_string())?
        .clone();

    let raw: u64 = lobby_id
        .trim()
        .parse()
        .map_err(|_| "Invalid Steam Lobby ID".to_string())?;
    let target = LobbyId::from_raw(raw);

    let (tx, rx) = mpsc::channel();
    ctx.client.matchmaking().join_lobby(target, move |res| {
        let _ = tx.send(res.map_err(|_| "Failed to join Steam lobby".to_string()));
    });

    let joined = tauri::async_runtime::spawn_blocking(move || {
        rx.recv_timeout(Duration::from_secs(10))
            .map_err(|_| "Timed out joining Steam lobby".to_string())?
    })
    .await
    .map_err(|e| format!("Task error: {}", e))??;

    if let Ok(mut guard) = ctx.lobby.lock() {
        *guard = Some(joined);
    }
    let members = collect_members(&ctx, joined);
    let _ = app.emit("steam-lobby-members", members);
    Ok(joined.raw().to_string())
}

#[tauri::command]
fn steam_leave_lobby(state: State<AppState>, app: AppHandle) -> Result<(), String> {
    let ctx = state
        .steam
        .as_ref()
        .ok_or_else(|| "Steam is not initialized".to_string())?;
    let prev = ctx.lobby.lock().ok().and_then(|mut g| g.take());
    if let Some(lobby_id) = prev {
        let my_id = ctx.client.user().steam_id();
        let networking = ctx.client.networking();
        for member in ctx.client.matchmaking().lobby_members(lobby_id) {
            if member != my_id {
                networking.close_p2p_session(member);
            }
        }
        ctx.client.matchmaking().leave_lobby(lobby_id);
    }
    let _ = app.emit("steam-lobby-members", Vec::<MemberInfo>::new());
    Ok(())
}

#[tauri::command]
fn steam_lobby_members(state: State<AppState>) -> Vec<MemberInfo> {
    let Some(ctx) = &state.steam else {
        return Vec::new();
    };
    let Some(lobby_id) = ctx.lobby.lock().ok().and_then(|g| *g) else {
        return Vec::new();
    };
    collect_members(ctx, lobby_id)
}

#[tauri::command]
fn steam_invite_overlay(state: State<AppState>) -> Result<(), String> {
    let ctx = state
        .steam
        .as_ref()
        .ok_or_else(|| "Steam is not initialized".to_string())?;
    let lobby_id = ctx
        .lobby
        .lock()
        .ok()
        .and_then(|g| *g)
        .ok_or_else(|| "Create or join a lobby first".to_string())?;
    ctx.client.friends().activate_invite_dialog(lobby_id);
    Ok(())
}

#[tauri::command]
fn steam_send_packet(payload: String, reliable: bool, state: State<AppState>) -> Result<(), String> {
    let Some(ctx) = &state.steam else {
        return Ok(());
    };
    let Some(lobby_id) = ctx.lobby.lock().ok().and_then(|g| *g) else {
        return Ok(());
    };
    let my_id = ctx.client.user().steam_id();
    let networking = ctx.client.networking();
    let send_type = if reliable {
        SendType::Reliable
    } else {
        SendType::UnreliableNoDelay
    };
    let bytes = payload.as_bytes();
    for member in ctx.client.matchmaking().lobby_members(lobby_id) {
        if member != my_id {
            networking.send_p2p_packet(member, send_type, bytes);
        }
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (steam_ctx, init_error) = match Client::init() {
        Ok(client) => (
            Some(Arc::new(SteamCtx {
                client,
                lobby: Mutex::new(None),
            })),
            None,
        ),
        Err(err) => (None, Some(format!("Steam init failed: {:?}", err))),
    };

    tauri::Builder::default()
        .manage(AppState {
            steam: steam_ctx.clone(),
            init_error,
        })
        .setup(move |app| {
            if let Some(ctx) = steam_ctx {
                let handle = app.handle().clone();
                let ctx_p2p = ctx.clone();
                let _cb_p2p = ctx.client.register_callback(move |req: P2PSessionRequest| {
                    let in_lobby = ctx_p2p
                        .lobby
                        .lock()
                        .ok()
                        .and_then(|g| *g)
                        .map(|lid| {
                            ctx_p2p
                                .client
                                .matchmaking()
                                .lobby_members(lid)
                                .contains(&req.remote)
                        })
                        .unwrap_or(false);
                    if in_lobby {
                        ctx_p2p.client.networking().accept_p2p_session(req.remote);
                    }
                });

                let handle_join = handle.clone();
                let _cb_join = ctx
                    .client
                    .register_callback(move |req: GameLobbyJoinRequested| {
                        let _ = handle_join.emit(
                            "steam-join-requested",
                            req.lobby_steam_id.raw().to_string(),
                        );
                    });

                let ctx_chat = ctx.clone();
                let handle_chat = handle.clone();
                let _cb_chat = ctx.client.register_callback(move |upd: LobbyChatUpdate| {
                    if let Ok(guard) = ctx_chat.lobby.lock() {
                        if *guard == Some(upd.lobby) {
                            let members = collect_members(&ctx_chat, upd.lobby);
                            let _ = handle_chat.emit("steam-lobby-members", members);
                        }
                    }
                });

                std::thread::spawn(move || {
                    let _keep_alive = (_cb_p2p, _cb_join, _cb_chat);
                    let mut buf = vec![0u8; 4096];
                    loop {
                        ctx.client.run_callbacks();
                        let networking = ctx.client.networking();
                        while let Some(size) = networking.is_p2p_packet_available() {
                            if size > buf.len() {
                                buf.resize(size, 0);
                            }
                            if let Some((sender, read_len)) = networking.read_p2p_packet(&mut buf) {
                                if let Ok(text) = std::str::from_utf8(&buf[..read_len]) {
                                    let _ = handle.emit(
                                        "steam-packet",
                                        PacketPayload {
                                            from: sender.raw().to_string(),
                                            data: text.to_string(),
                                        },
                                    );
                                }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(16));
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            steam_status,
            steam_create_lobby,
            steam_join_lobby,
            steam_leave_lobby,
            steam_lobby_members,
            steam_invite_overlay,
            steam_send_packet,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
