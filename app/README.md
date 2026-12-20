# Aayush TV — native app (v2)

Proper native app for Android + Windows. **No WebView** — native Flutter
screens and a native video player (media_kit / libmpv: HLS, DASH, MP4,
fullscreen, server switching), talking to the same backend as the site
(`aayush-tv-minter` API + Cinemeta catalog).

## Features

- **Home** — Trending, New on Aayush TV, Top Rated TV Shows, Top Movies rows
- **Movies** — search (merged catalogs), detail with overview/cast/rating,
  season/episode picker for series
- **Watch** — races the native servers in parallel, plays the first that
  answers, Server 1/2/… buttons to switch (no source names shown)
- **Download** — quality list; tap opens the direct download page in the
  browser (same flow as the site)
- **Channels** — live TV channel grid + search, native playback
- **Live** — featured live scores + playable live matches with server resolve
- Dark theme matching the site (#050508, red accent)

## Build

Platform folders (`android/`, `windows/`) are scaffolded in CI, not
committed — same pattern as v1:

```sh
cd app
flutter create --platforms=android,windows --org live.aayushlife --project-name aayush_tv .
python3 ../scripts/prepare_flutter_android.py   # label, permissions, icons, signing
flutter pub get
flutter analyze && flutter test
flutter build apk --release        # Android
flutter build windows --release    # Windows (on a Windows machine)
```

GitHub Actions (`.github/workflows/build.yml`) builds both and publishes
`AayushTV.apk` + `AayushTV-Windows.zip` as a Release.

Signing: APK is debug-signed for direct download (uninstall old app first
if an update refuses to install); Windows build is unsigned (SmartScreen:
More info → Run anyway). The old Electron/Capacitor wrappers in
`desktop/` + `mobile/` are kept for reference; v2 replaces them.
