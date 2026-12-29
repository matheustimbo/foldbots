#!/usr/bin/env python3
"""Checks an App Store provisioning profile, and writes what signing needs of it. The decoded profile comes on standard
input. Usage: testflight-profile.py ios|mac [<folder>]

It says what is wrong and never an id, a name or a number of the account. With a folder it writes there:
  entitlements.plist  what the app is signed with: what this app is, and no more than the profile gives
  options.plist       iOS: for xcodebuild -exportArchive
  certificate         the SHA-1 of the one certificate of the profile
  hidden              what no log may show, one to a line"""
import datetime
import hashlib
import pathlib
import plistlib
import sys

BUNDLE = "dev.foldbots.app"
mac = {"ios": False, "mac": True}[sys.argv[1]]
# The same two things have other names on a Mac.
IDENTIFIER = "com.apple.application-identifier" if mac else "application-identifier"
TEAM = "com.apple.developer.team-identifier"


def stop(why):
    sys.exit(f"FAIL the profile {why}. docs/testflight.md says how to make one")


try:
    profile = plistlib.loads(sys.stdin.buffer.read())
    given = profile["Entitlements"]
    certificates, uuid, platforms = profile["DeveloperCertificates"], profile["UUID"], profile.get("Platform", [])
except Exception:
    stop("is not one of an app")
if IDENTIFIER not in given or TEAM not in given or mac and "OSX" not in platforms:
    stop(f"is not one of an app for {'the Mac' if mac else 'iOS'}")
identifier, team = given[IDENTIFIER], given[TEAM]
if identifier.partition(".")[2] != BUNDLE:
    stop(f"is of another app, and has to be of {BUNDLE} alone")
if "ProvisionedDevices" in profile or profile.get("ProvisionsAllDevices") or given.get("get-task-allow") \
        or given.get("com.apple.security.get-task-allow"):
    stop("is not of the kind App Store Connect")
# Apple says it of the profiles of iOS. Whether one of a Mac has it is not written anywhere, so it is not asked for.
if not mac and not given.get("beta-reports-active"):
    stop("is not for TestFlight")
if len(certificates) != 1:
    stop("has more than one certificate")
left = profile["ExpirationDate"] - datetime.datetime.now(datetime.timezone.utc).replace(tzinfo=None)
if left.total_seconds() <= 0:
    stop("has expired")
if left.days < 30:
    print(f"::warning::The profile expires in {left.days} days. docs/testflight.md says how to renew it")

if len(sys.argv) > 2:
    out = pathlib.Path(sys.argv[2])
    certificate = hashlib.sha1(certificates[0]).hexdigest().upper()
    # The identifier is also what gives the app its place in the Keychain (apps/app/macos/Runner/SafePlace.swift).
    entitlements = {IDENTIFIER: identifier, TEAM: team}
    if given.get("beta-reports-active"):
        entitlements["beta-reports-active"] = True
    if mac:
        own = pathlib.Path(__file__).resolve().parent.parent / "apps/app/macos/Runner/Release.entitlements"
        entitlements = {**plistlib.loads(own.read_bytes()), **entitlements}
        if entitlements.get("com.apple.security.app-sandbox") is not True:
            sys.exit("FAIL Release.entitlements has no sandbox, and Apple takes no Mac app without it")
    else:
        entitlements["get-task-allow"] = False
        (out / "options.plist").write_bytes(plistlib.dumps({
            "method": "app-store-connect",
            "destination": "export",
            "signingStyle": "manual",
            "signingCertificate": certificate,
            "teamID": team,
            "provisioningProfiles": {BUNDLE: uuid},
            # The number of the build is ours. Xcode would ask Apple for another.
            "manageAppVersionAndBuildNumber": False,
            "uploadSymbols": True,
        }))
    (out / "entitlements.plist").write_bytes(plistlib.dumps(entitlements))
    (out / "certificate").write_text(certificate)
    secret = {team, identifier.partition(".")[0], uuid, certificate, profile.get("Name"), profile.get("TeamName")}
    (out / "hidden").write_text("".join(f"{one}\n" for one in sorted(filter(None, secret), key=len, reverse=True)), encoding="utf-8")
