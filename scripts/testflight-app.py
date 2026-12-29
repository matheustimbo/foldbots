#!/usr/bin/env python3
"""Checks a built app before it goes anywhere.
Usage: testflight-app.py ios <Runner.app or Runner.xcarchive> <version> [<build number>]
       testflight-app.py mac <FoldBots.app> <version> [<build number>]

The version is the pubspec's. It reads what Apple reads, and refuses what would leave a build waiting for a click in
App Store Connect, or refused there an hour later. docs/testflight.md gives the reasons."""
import pathlib
import plistlib
import struct
import sys

kind, app, version = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3]
if kind not in ("ios", "mac"):
    sys.exit("FAIL the app is ios or mac")
wrong = []


def no_link(*paths):
    for path in paths:
        if path.is_symlink():
            sys.exit(f"FAIL {path.name} of the app is a link")


if kind == "ios" and (app / "Products").is_dir():
    archive, app = app, app / "Products/Applications/Runner.app"
    no_link(archive / "Info.plist")
    # Without it Xcode exports nothing. It leaves it out when it does not take the archive for one of an app.
    about = plistlib.loads((archive / "Info.plist").read_bytes()).get("ApplicationProperties", {})
    if about.get("ApplicationPath") != "Applications/Runner.app":
        wrong.append("the archive has no ApplicationProperties of the app, and cannot be exported")
inside = app / "Contents" if kind == "mac" else app
no_link(app, inside, inside / "Info.plist")
info = plistlib.loads((inside / "Info.plist").read_bytes())


def has(key, want):
    if info.get(key) != want:
        wrong.append(f"{key} has to be {want!r}, and is {info.get(key)!r}")


def programs(path):
    """What a file has for each processor, as {processor: type}. Nothing for a file that is no program."""
    with open(path, "rb") as file:
        head = file.read(4096)
        at = [0]
        # A file for several processors: a number at the start says which of the two kinds, with places of 32 or 64 bits.
        one = {b"\xca\xfe\xba\xbe": ">5I", b"\xca\xfe\xba\xbf": ">2I2Q2I"}.get(head[:4])
        if one and len(head) >= 8:
            count = struct.unpack(">I", head[4:8])[0]
            if count > 20:  # a class of Java begins so too
                return {}
            at = [struct.unpack_from(one, head, 8 + struct.calcsize(one) * n)[2] for n in range(count)]
        found = {}
        for start in at:
            file.seek(start)
            magic, processor, _, sort = struct.unpack("<4I", file.read(16).ljust(16, b"\0"))
            if magic == 0xFEEDFACF:
                found[{0x01000007: "x86_64", 0x0100000C: "arm64"}.get(processor, hex(processor))] = sort
        return found


def check_mac():
    has("LSApplicationCategoryType", "public.app-category.productivity")
    has("CFBundleSupportedPlatforms", ["MacOSX"])
    has("CFBundleExecutable", "FoldBots")
    # TestFlight is not on an older one, and Apple takes an app for arm64 alone only from there on.
    if int(str(info.get("LSMinimumSystemVersion") or 0).split(".")[0]) < 12:
        wrong.append(f"LSMinimumSystemVersion has to be 12 or newer, and is {info.get('LSMinimumSystemVersion')!r}")
    if not info.get("CFBundleIconFile") or not (inside / "Resources/AppIcon.icns").is_file():
        wrong.append("it has no icon in an .icns")
    main, root, closed = inside / "MacOS/FoldBots", app.resolve(), []
    if not main.is_file():
        wrong.append("it has no program")
    for path in sorted(app.rglob("*")):
        name = path.relative_to(app)
        if path.is_symlink():
            if path.readlink().is_absolute() or root not in path.resolve().parents:
                wrong.append(f"{name} is a link that leads out of the app")
            continue
        mode = path.stat().st_mode
        if mode & 0o444 != 0o444 or path.is_dir() and mode & 0o111 != 0o111:
            closed.append(str(name))
        if not path.is_file():
            continue
        built = programs(path)
        if not built:
            continue
        if set(built) != {"x86_64", "arm64"}:
            wrong.append(f"{name} is for {' and '.join(sorted(built))}, and has to be for arm64 and x86_64")
        # Each program needs a sandbox and a signature of its own, and the signing gives them to one.
        if path != main and (2 in built.values() or name.parts[:2] != ("Contents", "Frameworks")):
            wrong.append(f"{name} is a program that scripts/testflight-send.sh does not know how to sign")
    if closed:
        wrong.append(f"{len(closed)} files are not for everybody to read, and Apple refuses that in a package: {closed[0]}")


has("CFBundleIdentifier", "dev.foldbots.app")
has("CFBundleShortVersionString", version)
if len(sys.argv) > 4:
    has("CFBundleVersion", sys.argv[4])
has("ITSAppUsesNonExemptEncryption", False)
if not info.get("NSLocalNetworkUsageDescription"):
    wrong.append("NSLocalNetworkUsageDescription is missing")
if kind == "ios":
    has("UIDeviceFamily", [1, 2])
    # Apple takes no build made with an older kit.
    if int(str(info.get("DTSDKName", "iphoneos0")).removeprefix("iphoneos").split(".")[0]) < 26:
        wrong.append(f"it was built with {info.get('DTSDKName')}, and Apple takes iOS 26 or newer")
    resources, engine = app, "Flutter.framework/PrivacyInfo.xcprivacy"
else:
    check_mac()
    resources, engine = inside / "Resources", "FlutterMacOS.framework/Resources/PrivacyInfo.xcprivacy"
if not (resources / "Assets.car").is_file():
    wrong.append("it has no icon")
# Flutter's engine calls APIs that need a reason, and says it itself. The app's own code calls none (docs/testflight.md).
if not (inside / "Frameworks" / engine).is_file():
    wrong.append("the privacy manifest of Flutter is missing")
if wrong:
    sys.exit("\n".join("FAIL " + one for one in wrong))
print(f"ok the app is {version} ({info['CFBundleVersion']}), built with {info.get('DTSDKName')}. In it:",
      ", ".join(sorted(one.name for one in (inside / "Frameworks").iterdir())))
