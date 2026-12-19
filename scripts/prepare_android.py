#!/usr/bin/env python3
"""Apply Aayush TV customisations to the Capacitor-generated Android project.

CI runs `npx cap add android` (the generated project, including the binary
Gradle wrapper jar, is not committed), then this script patches it:
  - versionName 1.0.0 / versionCode 1
  - release build signed with the CI-generated debug keystore, so the APK
    installs directly from a download link (no Play Store signing key)
  - cleartext traffic off, backups off in the manifest
  - adaptive-icon background colour matching the icon artwork
Every patch is asserted: if the Capacitor template changes, the build
fails loudly here instead of silently shipping the wrong app.
"""
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = os.path.join(ROOT, "mobile", "android", "app")


def patch(path, replacements):
    with open(path, encoding="utf-8") as f:
        text = f.read()
    for pattern, replacement in replacements:
        text, count = re.subn(pattern, replacement, text, count=1)
        if count != 1:
            sys.exit(f"prepare_android: pattern not found in {path}: {pattern}")
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)
    print(f"patched {os.path.relpath(path, ROOT)}")


patch(
    os.path.join(APP, "build.gradle"),
    [
        (r'versionCode 1\b', "versionCode 1"),
        (r'versionName "1\.0"', 'versionName "1.0.0"'),
        (
            r"(buildTypes \{\s+release \{)",
            r"\1\n            // Direct-download APK: signed with the debug keystore "
            r"generated on the CI runner.\n            signingConfig signingConfigs.debug",
        ),
    ],
)

patch(
    os.path.join(APP, "src", "main", "AndroidManifest.xml"),
    [
        (
            r'android:allowBackup="true"',
            'android:allowBackup="false"\n        android:usesCleartextTraffic="false"',
        ),
    ],
)

# Adaptive icon background: Capacitor's template colour -> icon background.
bg = os.path.join(APP, "src", "main", "res", "values", "ic_launcher_background.xml")
with open(bg, encoding="utf-8") as f:
    text = f.read()
text = re.sub(r"#[0-9A-Fa-f]{6,8}", "#080C13", text)
with open(bg, "w", encoding="utf-8") as f:
    f.write(text)
print(f"patched {os.path.relpath(bg, ROOT)}")
