# Aayush TV Windows (Tauri)

Exact website UI (bundled copy of aayush-tv site in ui/) in a fast Rust/Tauri shell. Backend calls go to minter.balenshah.tech + workers.dev, same as site. Playback uses site player in WebView2; on video error a toast offers native mpv (bundled mpv folder). Downloads open in browser like site. Ctrl+Shift+D = diagnostics. Log: %APPDATA%/AayushTV/app.log

Sync ui/: copy site repo files (text) into ui/ before release.
