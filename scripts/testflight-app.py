#!/usr/bin/env python3
"""Checks a built iOS app before it goes anywhere.
Usage: testflight-app.py <Runner.app or Runner.xcarchive> <version> [<build number>]

The version is the pubspec's. It reads what Apple reads, and refuses what would leave a build waiting for a click in
App Store Connect, or refused there an hour later. docs/testflight.md gives the reasons."""
import pathlib
import plistlib
import sys

app, version = pathlib.Path(sys.argv[1]), sys.argv[2]
wrong = []
if (app / "Products").is_dir():
    archive, app = app, app / "Products/Applications/Runner.app"
    for path in (archive / "Info.plist", app / "Info.plist"):
        if path.is_symlink():
            sys.exit(f"FAIL {path.name} of the archive is a link")
    # Without it Xcode exports nothing. It leaves it out when it does not take the archive for one of an app.
    about = plistlib.loads((archive / "Info.plist").read_bytes()).get("ApplicationProperties", {})
    if about.get("ApplicationPath") != "Applications/Runner.app":
        wrong.append("the archive has no ApplicationProperties of the app, and cannot be exported")
info = plistlib.loads((app / "Info.plist").read_bytes())


def has(key, want):
    if info.get(key) != want:
        wrong.append(f"{key} has to be {want!r}, and is {info.get(key)!r}")


has("CFBundleIdentifier", "dev.foldbots.app")
has("CFBundleShortVersionString", version)
if len(sys.argv) > 3:
    has("CFBundleVersion", sys.argv[3])
has("ITSAppUsesNonExemptEncryption", False)
has("UIDeviceFamily", [1, 2])
if not info.get("NSLocalNetworkUsageDescription"):
    wrong.append("NSLocalNetworkUsageDescription is missing")
# Apple takes no build made with an older kit.
if int(str(info.get("DTSDKName", "iphoneos0")).removeprefix("iphoneos").split(".")[0]) < 26:
    wrong.append(f"it was built with {info.get('DTSDKName')}, and Apple takes iOS 26 or newer")
if not (app / "Assets.car").is_file():
    wrong.append("it has no icon")
# Flutter's engine calls APIs that need a reason, and says it itself. The app's own code calls none (docs/testflight.md).
if not (app / "Frameworks/Flutter.framework/PrivacyInfo.xcprivacy").is_file():
    wrong.append("the privacy manifest of Flutter is missing")
if wrong:
    sys.exit("\n".join("FAIL " + one for one in wrong))
print(f"ok the app is {version} ({info['CFBundleVersion']}), built with {info['DTSDKName']}. In it:",
      ", ".join(sorted(one.name for one in (app / "Frameworks").iterdir())))
