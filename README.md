# Brickwild Island — Tauri + Steamworks Multiplayer

## Prerequisites
1. **Steam client running** and logged in.
2. **Steamworks SDK redistributable**: Download the Steamworks SDK from [partner.steamgames.com](https://partner.steamgames.com/), and copy the platform library from `redistributable_bin/` (`steam_api64.dll` on Windows, `libsteam_api.so` on Linux, `libsteam_api.dylib` on macOS) next to the built executable (or into `src-tauri/` for `cargo tauri dev`).
3. **App ID**: `src-tauri/steam_appid.txt` is pre-configured with `480` (Valve's Spacewar test AppID) for local development. Replace `480` with your own Steam AppID before shipping.

## Running
```bash
cd src-tauri
cargo tauri dev
```

## Controls
- **Multiplayer**: Click **Multiplayer** on the title screen or press **P** (Pause) -> **Multiplayer** to host a Friends-Only/Public lobby, invite Steam friends, or join by Lobby ID.
- **Gameplay**: `WASD` move, `Shift` tap to roll/dodge (hold to sprint), `L` lock onto enemies, `E`/Click swing & execute, `Q`/Right-Click deflect, `F` use/talk/drive, `K` mouse lock.
