#!/usr/bin/env python3
"""The core's App ID and Developer ID provisioning profile, through the App Store Connect API, in place of the
developer portal's pages (docs/design/mac-process-model.md, section 6). A release is signed with Developer ID, and of
the four bundles only the core needs a profile: its Keychain access group (the core's own, dev.hviid.Cera.Core), and
its communication and time-sensitive notification entitlements, are entitlements only a profile grants, with App Groups
on so the profile grants the team-prefixed group too. The three apps carry no profile. Standard library and openssl only, so it runs on the Mac as it is. From Vox Nubis's.

    mac/release-profile.py check    what the team has: the App ID, its capabilities and Developer ID profiles, the
                                    Developer ID Application certificates; reads, changes nothing
    mac/release-profile.py make     registers the App ID where it is missing, and makes a Developer ID profile for it
                                    with the team's Developer ID Application certificates, saved in
                                    mac/build/release-profile/ and installed for Xcode
    mac/release-profile.py verify APP
                                    holds the core's embedded profile in a signed Cera Mail.app to what the signed core
                                    claims: its Keychain group, its App Group and each restricted entitlement, the
                                    profile's expiry and the App ID; exits 1 on any that the profile does not grant
                                    (mac/release.sh runs it)
    mac/release-profile.py fetch    saves the App ID's active Developer ID profile in mac/build/release-profile/,
                                    prints the entitlements it grants, and installs it for Xcode

Installed for Xcode: copied as UUID.provisionprofile into ~/Library/Developer/Xcode/UserData/Provisioning Profiles,
where Xcode and mac/release.sh read them (never opened in Finder). mac/release.sh takes the saved one in
mac/build/release-profile/ by itself, or the one CORE_PROFILE names by its UUID.

It reads the API key as mac/dev-app.sh does: ASC_KEY_ID and ASC_ISSUER_ID from the environment or the git-ignored
mac/.env.local, the key from ASC_KEY_FILE, else ~/.appstoreconnect/private_keys/AuthKey_<ASC_KEY_ID>.p8.
"""
import base64
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

MAC = Path(__file__).resolve().parent
API = "https://api.appstoreconnect.apple.com"
SAVED = MAC / "build/release-profile"
# The one signed piece of the release that needs a profile: its bundle identifier, the App ID's name and capabilities,
# the profile's name, the file it is saved as and the variable mac/release.sh names it by.
PIECES = (
    {"identifier": "dev.hviid.Cera.Core", "name": "Cera Core", "capabilities": ("APP_GROUPS", "USERNOTIFICATIONS_COMMUNICATION", "USERNOTIFICATIONS_TIMESENSITIVE"),
     "profile": "Cera Core Developer ID", "file": "CeraCore.provisionprofile", "variable": "CORE_PROFILE"},
)
CERTIFICATE_TYPES = ("DEVELOPER_ID_APPLICATION", "DEVELOPER_ID_APPLICATION_G2")
# Where Xcode reads installed profiles (Xcode 16 and later), by UUID.
INSTALLED = Path.home() / "Library/Developer/Xcode/UserData/Provisioning Profiles"


def install(saved, attributes, piece):
    """The saved profile copied where Xcode reads it, as UUID.provisionprofile; the line that names it for a release."""
    uuid = attributes.get("uuid")
    if sys.platform != "darwin" or not uuid:
        return f"  copy {saved.relative_to(MAC.parent)} into {INSTALLED} on the Mac as {uuid}.provisionprofile"
    INSTALLED.mkdir(parents=True, exist_ok=True)
    target = INSTALLED / f"{uuid}.provisionprofile"
    target.write_bytes(saved.read_bytes())
    print(f"  installed for Xcode as {target}")
    return f"  {piece['variable']}={uuid}"


def environment():
    """ASC_KEY_ID and ASC_ISSUER_ID from the environment, else from mac/.env.local (KEY=value lines)."""
    values = {}
    local = MAC / ".env.local"
    if local.is_file():
        for line in local.read_text().splitlines():
            key, _, value = line.partition("=")
            if key.strip() in ("ASC_KEY_ID", "ASC_ISSUER_ID", "ASC_KEY_FILE"):
                values[key.strip()] = value.strip().strip('"').strip("'")
    values.update({key: os.environ[key] for key in ("ASC_KEY_ID", "ASC_ISSUER_ID", "ASC_KEY_FILE") if key in os.environ})
    return values


def token():
    values = environment()
    key_id, issuer = values.get("ASC_KEY_ID"), values.get("ASC_ISSUER_ID")
    if not key_id or not issuer:
        sys.exit("ASC_KEY_ID and ASC_ISSUER_ID are needed (the environment, or mac/.env.local)")
    key = Path(values.get("ASC_KEY_FILE") or Path.home() / f".appstoreconnect/private_keys/AuthKey_{key_id}.p8")
    if not key.is_file():
        sys.exit(f"no API key at {key}")

    def encoded(value):
        raw = value if isinstance(value, bytes) else json.dumps(value, separators=(",", ":")).encode()
        return base64.urlsafe_b64encode(raw).rstrip(b"=").decode()

    now = int(time.time())
    signing = encoded({"alg": "ES256", "kid": key_id, "typ": "JWT"}) + "." + encoded(
        {"iss": issuer, "iat": now, "exp": now + 1200, "aud": "appstoreconnect-v1"})
    der = subprocess.run(["openssl", "dgst", "-sha256", "-sign", str(key)], input=signing.encode(),
                         capture_output=True, check=True).stdout
    # openssl gives the signature as DER (a sequence of r and s); a JWT carries the two numbers, 32 bytes each.
    numbers, at = [], 2 + (1 if der[1] & 0x80 else 0)
    for _ in range(2):
        length = der[at + 1]
        numbers.append(int.from_bytes(der[at + 2:at + 2 + length], "big").to_bytes(32, "big"))
        at += 2 + length
    return signing + "." + encoded(b"".join(numbers))


class Connect:
    def __init__(self):
        self.token = token()

    def call(self, method, path, body=None, params=None):
        url = path if path.startswith("http") else API + path
        if params:
            url += "?" + urllib.parse.urlencode(params)
        request = urllib.request.Request(url, method=method, data=json.dumps(body).encode() if body else None,
                                         headers={"Authorization": f"Bearer {self.token}",
                                                  "Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=60) as response:
                raw = response.read()
                return json.loads(raw) if raw else None
        except urllib.error.HTTPError as error:
            detail = error.read().decode(errors="replace")
            try:
                detail = "; ".join(f"{item.get('title')}: {item.get('detail')}" for item in json.loads(detail)["errors"])
            except (ValueError, KeyError, AttributeError):
                pass
            raise RuntimeError(f"{method} {path}: {error.code} {detail}") from None

    def all(self, path, **params):
        """Every item of a list, page by page."""
        items, answer = [], self.call("GET", path, params=params or None)
        while True:
            items += answer.get("data") or []
            following = (answer.get("links") or {}).get("next")
            if not following:
                return items
            answer = self.call("GET", following)

    def create(self, kind, attributes, relationships=None):
        data = {"type": kind, "attributes": attributes}
        if relationships:
            data["relationships"] = relationships
        return self.call("POST", f"/v1/{kind}", {"data": data})["data"]


def bundle_id(connect, identifier):
    found = [item for item in connect.all("/v1/bundleIds", **{"filter[identifier]": identifier})
             if item["attributes"]["identifier"] == identifier]
    return found[0] if found else None


def capabilities(connect, app):
    return {item["attributes"].get("capabilityType") for item in connect.all(f"/v1/bundleIds/{app['id']}/bundleIdCapabilities")}


def certificates(connect):
    """The team's Developer ID Application certificates that have not expired."""
    found = connect.all("/v1/certificates", **{"filter[certificateType]": ",".join(CERTIFICATE_TYPES)})
    now = time.strftime("%Y-%m-%dT%H:%M:%S", time.gmtime())
    return [item for item in found if (item["attributes"].get("expirationDate") or "9") > now]


def profiles(connect, app):
    found = connect.all(f"/v1/bundleIds/{app['id']}/profiles")
    return [item for item in found if item["attributes"].get("profileType") == "MAC_APP_DIRECT"]


def check():
    connect = Connect()
    found = certificates(connect)
    print(f"Developer ID Application certificates: {len(found)}")
    for item in found:
        attributes = item["attributes"]
        print(f"  {attributes.get('name')} ({attributes.get('certificateType')}), until {attributes.get('expirationDate')}")
    for piece in PIECES:
        identifier = piece["identifier"]
        app = bundle_id(connect, identifier)
        if app is None:
            print(f"App ID {identifier}: not registered (make registers it)")
            continue
        has = capabilities(connect, app)
        missing = [name for name in piece["capabilities"] if name not in has]
        print(f"App ID {identifier}: registered ({app['attributes'].get('platform')}, {app['attributes'].get('name')}), "
              f"capabilities: {', '.join(sorted(has)) or 'none'}" + (f"; missing {', '.join(missing)}" if missing else ""))
        made = profiles(connect, app)
        print(f"  Developer ID profiles: {len(made)} (mac/release.sh's {piece['variable']})")
        for item in made:
            attributes = item["attributes"]
            print(f"  \"{attributes.get('name')}\" ({attributes.get('profileState')}), until {attributes.get('expirationDate')}")
    return 0


def make():
    connect = Connect()
    found = certificates(connect)
    if not found:
        sys.exit("the team has no Developer ID Application certificate: only the Account Holder can make one, in the "
                 "developer portal (the release skill)")
    commands = []
    for piece in PIECES:
        identifier = piece["identifier"]
        app = bundle_id(connect, identifier)
        if app is None:
            app = connect.create("bundleIds", {"identifier": identifier, "name": piece["name"], "platform": "MAC_OS"})
            print(f"registered the App ID {identifier}")
        else:
            print(f"the App ID {identifier} is registered already")
        has = capabilities(connect, app)
        for name in piece["capabilities"]:
            if name not in has:
                connect.create("bundleIdCapabilities", {"capabilityType": name},
                               {"bundleId": {"data": {"type": "bundleIds", "id": app["id"]}}})
                print(f"  turned {name} on")
        try:
            profile = connect.create("profiles", {"name": piece["profile"], "profileType": "MAC_APP_DIRECT"}, {
                "bundleId": {"data": {"type": "bundleIds", "id": app["id"]}},
                "certificates": {"data": [{"type": "certificates", "id": item["id"]} for item in found]},
            })
        except RuntimeError as error:
            sys.exit(f"Apple refused the profile ({error}): the API key's role may not make Developer ID profiles, or "
                     f"one named \"{piece['profile']}\" exists. The App ID {identifier} is registered; make the profile "
                     "in the developer portal (the release skill)")
        attributes = profile["attributes"]
        saved = SAVED / piece["file"]
        saved.parent.mkdir(parents=True, exist_ok=True)
        saved.write_bytes(base64.b64decode(attributes["profileContent"]))
        print(f"  made the profile \"{attributes['name']}\" (Developer ID, {attributes.get('uuid')}), until "
              f"{attributes.get('expirationDate')}, saved as {saved.relative_to(MAC.parent)}")
        commands.append(install(saved, attributes, piece))
    print("mac/release.sh takes the one saved in mac/build/release-profile/ by itself; to name one instead:")
    print("\n".join(commands))
    return 0


def fetch():
    connect = Connect()
    commands = []
    for piece in PIECES:
        app = bundle_id(connect, piece["identifier"])
        if app is None:
            sys.exit(f"the App ID {piece['identifier']} is not registered (make registers it)")
        active = [item for item in profiles(connect, app) if item["attributes"].get("profileState") == "ACTIVE"]
        if not active:
            print(f"{piece['identifier']}: no active Developer ID profile")
            continue
        attributes = max(active, key=lambda item: item["attributes"].get("expirationDate") or "")["attributes"]
        saved = SAVED / piece["file"]
        saved.parent.mkdir(parents=True, exist_ok=True)
        saved.write_bytes(base64.b64decode(attributes["profileContent"]))
        print(f"saved \"{attributes['name']}\" ({attributes.get('uuid')}), until {attributes.get('expirationDate')}, "
              f"as {saved.relative_to(MAC.parent)}")
        # What it grants: the plist inside the signed profile (`security cms -D` on the Mac).
        decoded = subprocess.run(["security", "cms", "-D", "-i", str(saved)], capture_output=True, check=False)
        if decoded.returncode == 0:
            import plistlib
            granted = plistlib.loads(decoded.stdout).get("Entitlements", {})
            for key in sorted(granted):
                print(f"  {key}")
        commands.append(install(saved, attributes, piece))
    print("mac/release.sh takes the one saved in mac/build/release-profile/ by itself; to name one instead:")
    print("\n".join(commands))
    return 0


def decoded(path):
    """A signed profile's plist: `security cms -D` on the Mac."""
    import plistlib
    result = subprocess.run(["security", "cms", "-D", "-i", str(path)], capture_output=True, check=False)
    if result.returncode != 0:
        sys.exit(f"{path} is not a readable provisioning profile")
    return plistlib.loads(result.stdout)


def granted_by(patterns, wanted):
    """Whether a profile's list grants one group: the group itself, or a pattern ending in * that it starts with."""
    return any(item == wanted or (item.endswith("*") and wanted.startswith(item[:-1])) for item in patterns)


def verify(app):
    """The core of a signed Cera Mail.app held to its embedded profile (mac/release.sh's check that a release still
    carries what only a profile grants: the Keychain group, the notifications). The team's prefix is not printed."""
    import datetime
    import plistlib
    core = Path(app) / "Contents/Helpers/Cera.app"
    embedded = core / "Contents/embedded.provisionprofile"
    if not embedded.is_file():
        sys.exit(f"the core has no embedded profile at {embedded}")
    profile = decoded(embedded)
    granted = profile.get("Entitlements", {})
    team = (profile.get("TeamIdentifier") or [""])[0]
    shown = lambda text: str(text).replace(team, "TEAM") if team else str(text)
    claimed = subprocess.run(["codesign", "-d", "--entitlements", "-", "--xml", str(core)], capture_output=True, check=False)
    if claimed.returncode != 0 or not claimed.stdout.strip():
        sys.exit(f"the core's signed entitlements cannot be read: {claimed.stderr.decode(errors='replace').strip()}")
    signed = plistlib.loads(claimed.stdout)
    problems, checked = [], []
    expires = profile.get("ExpirationDate")
    if expires is not None and expires <= datetime.datetime.now(expires.tzinfo):
        problems.append(f"the profile expired {expires}")
    identifier = signed.get("com.apple.application-identifier")
    if identifier is not None and identifier != granted.get("com.apple.application-identifier"):
        problems.append(f"the core is signed as {shown(identifier)}, the profile is for "
                        f"{shown(granted.get('com.apple.application-identifier'))}")
    for key, value in sorted(signed.items()):
        if key in ("com.apple.application-identifier", "com.apple.developer.team-identifier"):
            continue
        restricted = key in ("keychain-access-groups", "com.apple.security.application-groups") or \
            key.startswith("com.apple.developer.")
        if not restricted:
            continue
        have = granted.get(key)
        if isinstance(value, list):
            missing = [item for item in value if not granted_by(have or [], item)]
            if missing:
                problems.append(f"{key}: {', '.join(shown(item) for item in missing)} not granted by the profile")
            else:
                checked.append(f"{key} ({', '.join(shown(item) for item in value)})")
        elif have != value:
            problems.append(f"{key} is {value!r} in the core and {have!r} in the profile")
        else:
            checked.append(key)
    if "keychain-access-groups" not in signed:
        problems.append("the core is signed with no keychain-access-groups: its secrets would have no home")
    if problems:
        for problem in problems:
            print(f"mac/release-profile.py: {problem}", file=sys.stderr)
        return 1
    print(f"the core's profile \"{profile.get('Name')}\" ({profile.get('UUID')}) covers: " + "; ".join(checked))
    return 0


if __name__ == "__main__":
    command = sys.argv[1] if len(sys.argv) >= 2 else ""
    if command == "verify" and len(sys.argv) == 3:
        sys.exit(verify(sys.argv[2]))
    if command not in ("check", "make", "fetch") or len(sys.argv) != 2:
        sys.exit(__doc__)
    try:
        sys.exit({"check": check, "make": make, "fetch": fetch}[command]())
    except RuntimeError as error:
        sys.exit(f"mac/release-profile.py: {error}")
