# Aayush TV apps

Downloadable apps for [Aayush TV](https://aayushlife.live/) — Live TV,
Movies & Shows. Both apps load the live site, so channels, movies and
matches are always up to date without updating the app.

## Download

Grab the latest build from the
[Releases page](https://github.com/Aayushjoshi12/aayush-tv-app/releases/latest),
or from the site's [download page](https://aayushlife.live/download.html):

- **Windows:** `AayushTV.exe` — a single portable file, no installer, no
  zip. Double-click and watch. Shortcuts: `Ctrl+H` home, `Ctrl+R` reload,
  `Alt+Left/Right` back/forward, `F11` fullscreen.
  The exe is not code-signed yet, so Windows SmartScreen may warn about an
  "unknown publisher": click **More info → Run anyway**.
- **Android:** `AayushTV.apk` — download on your phone and open it; allow
  your browser to install apps when Android asks. If an update refuses to
  install over an older copy, uninstall the old app first.

## How it's built

GitHub Actions (`.github/workflows/build.yml`) builds both apps on every
push to `main` and publishes them as a GitHub Release:

- `desktop/` — Electron wrapper (`main.js` loads https://aayushlife.live/),
  packaged with electron-builder as a single-file Windows portable exe on
  a Windows runner.
- `mobile/` — Capacitor 8 Android wrapper for the same site
  (`live.aayushlife.tv`). The generated `android/` project is not
  committed; CI creates it with `npx cap add android`, applies
  `scripts/prepare_android.py`, and builds a release APK on an Ubuntu
  runner with JDK 21 and Android SDK 36. The APK is signed with a
  debug keystore generated on the CI runner, which is fine for direct
  download installs but is not a Play Store signing key.
- `scripts/make_icons.py` — generates every icon/splash PNG and the
  Windows `.ico` from source, so no binary assets live in git.

iOS is not included (it needs a Mac build and an Apple developer account);
on iPhone/iPad, open the site in Safari and use "Add to Home Screen".

## v2 — proper native app (Android + Windows)

`app/` is a real native Flutter app (no WebView): native screens and a
native video player for Movies, Live Channels and Live Sports, using the
same backend as the site. See `app/README.md`. CI builds
`AayushTV.apk` + `AayushTV-Windows.zip` and publishes them as a Release;
the v1 Electron/Capacitor wrappers above are kept for reference.
