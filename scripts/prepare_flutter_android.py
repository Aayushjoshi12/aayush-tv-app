#!/usr/bin/env python3
"""Prepare the CI-scaffolded Flutter Android project (app/android).

Run after `flutter create --platforms=android` inside app/:
  python3 ../scripts/prepare_flutter_android.py

- App label "Aayush TV", INTERNET permission, cleartext allowed
  (some live channel streams are plain HTTP).
- Release build signed with the debug keystore (direct-download APK,
  same approach as v1; not a Play Store key).
- Launcher icons generated from scripts/make_icons.py artwork.
"""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from make_icons import render, write_png, TRANSPARENT  # noqa: E402

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ANDROID = os.path.join(ROOT, "app", "android")
APP = os.path.join(ANDROID, "app")


def patch(path, fn):
    with open(path) as f:
        text = f.read()
    new = fn(text)
    if new != text:
        with open(path, "w") as f:
            f.write(new)
        print("patched", os.path.relpath(path, ROOT))


def manifest(text):
    text = text.replace('android:label="aayush_tv"', 'android:label="Aayush TV"')
    if "android.permission.INTERNET" not in text:
        text = text.replace(
            "<application",
            '<uses-permission android:name="android.permission.INTERNET"/>\n    <application',
            1,
        )
    if "usesCleartextTraffic" not in text:
        text = text.replace(
            "<application",
            '<application android:usesCleartextTraffic="true"',
            1,
        )
    return text


def gradle(text):
    # minSdk 24 for media_kit/libmpv; debug signing for release.
    text = re.sub(r"minSdk\s*=\s*flutter\.minSdkVersion", "minSdk = 24", text)
    text = re.sub(r"minSdkVersion\s+flutter\.minSdkVersion", "minSdkVersion 24", text)
    text = text.replace(
        'signingConfig = signingConfigs.getByName("debug")',
        'signingConfig = signingConfigs.getByName("debug")',
    )
    if "signingConfigs" not in text.split("release")[-1]:
        text = re.sub(
            r"(release\s*\{)",
            r'\1\n            signingConfig = signingConfigs.getByName("debug")',
            text,
            count=1,
        )
    return text


def icons():
    res = os.path.join(APP, "src", "main", "res")
    densities = {"mdpi": 48, "hdpi": 72, "xhdpi": 96, "xxhdpi": 144, "xxxhdpi": 192}
    for density, size in densities.items():
        folder = os.path.join(res, f"mipmap-{density}")
        write_png(os.path.join(folder, "ic_launcher.png"), size, render(size))
    print("launcher icons written")


if __name__ == "__main__":
    if not os.path.isdir(APP):
        sys.exit(f"Android project not found at {APP} (flutter create first)")
    patch(os.path.join(APP, "src", "main", "AndroidManifest.xml"), manifest)
    for name in ("build.gradle.kts", "build.gradle"):
        path = os.path.join(APP, name)
        if os.path.exists(path):
            patch(path, gradle)
    icons()
    print("flutter android prepared")
