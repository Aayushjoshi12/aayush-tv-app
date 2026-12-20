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


def patch_media_kit_plugins():
    """media_kit plugins ship AGP 8-style Groovy DSL (compileSdkVersion,
    $buildDir, AGP 8.13 classpath) which AGP 9 / Gradle 9 reject.
    Patch the pub-cache copies in CI before building."""
    import glob
    import subprocess

    # Ensure packages are in the pub cache (CI runs this before pub get).
    try:
        subprocess.run(
            ["flutter", "pub", "get"],
            cwd=os.path.join(ROOT, "app"),
            check=False,
        )
    except OSError:
        pass
    roots = [os.environ.get("PUB_CACHE"), os.path.expanduser("~/.pub-cache")]
    patterns = [
        "hosted/pub.dev/*/android/build.gradle",
    ]
    for root in roots:
        if not root:
            continue
        for pattern in patterns:
            for path in glob.glob(os.path.join(root, pattern)):
                def fix(text):
                    text = text.replace(
                        "classpath 'com.android.tools.build:gradle:8.13.0'",
                        "classpath 'com.android.tools.build:gradle:9.3.1'",
                    )
                    text = re.sub(
                        r"(?m)^(\s*)compileSdkVersion[ \t]+(?=\d)",
                        r"\1compileSdk = ",
                        text,
                    )
                    text = re.sub(
                        r"(?m)^(\s*)minSdkVersion[ \t]+(?=[\d])",
                        r"\1minSdk = ",
                        text,
                    )
                    text = text.replace(
                        "minSdkVersion flutter.minSdkVersion",
                        "minSdk = flutter.minSdkVersion",
                    )
                    text = text.replace(
                        '"$buildDir/output"',
                        'new File(layout.buildDirectory.get().asFile, "output")',
                    )
                    text = text.replace(
                        'file("$buildDir/output")',
                        'new File(layout.buildDirectory.get().asFile, "output")',
                    )
                    text = re.sub(
                        r'file\("\$buildDir/(v1\.1\.7/[^"]+\.jar)"\)',
                        r'new File(layout.buildDirectory.get().asFile, "\1")',
                        text,
                    )
                    return text

                patch(path, fix)
                print("patched media_kit plugin", path)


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
    patch_media_kit_plugins()
    # Surface the real Gradle failure as a GitHub annotation (logs are
    # not readable through the connector).
    root_gradle = os.path.join(ANDROID, "build.gradle.kts")
    if os.path.exists(root_gradle):
        with open(root_gradle, "a") as f:
            f.write(
                "\ngradle.buildFinished {\n"
                "    val failure = this.failure\n"
                "    if (failure != null) {\n"
                "        var cause: Throwable? = failure\n"
                "        while (cause != null) {\n"
                "            println(\"::error::GRADLE-FAIL \" + cause.toString().replace(\"\\n\", \" \"))\n"
                "            cause = cause.cause\n"
                "        }\n"
                "    }\n"
                "}\n"
            )
    print("flutter android prepared")
