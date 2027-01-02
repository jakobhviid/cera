#!/usr/bin/env python3
"""The Mac apps' offline checks, on a Mac: `python3 mac/check.py`. From Vox Nubis's.

- The entitlements and Info.plists against docs/design/mac-process-model.md, section 6: every process sandboxed in the
  App Group; only the core holds a Keychain group, its own; no network entitlement in Cera Calendar and Cera Contacts,
  and network.client alone in Cera Mail (for WKWebView); the core's network.client and network.server (the local server
  on loopback); the core with no Dock icon; the non-affiliation notice in the core's About words and each extension's
  Info.plist;
  Sparkle's keys in Cera Mail (the host) and the core, and its installer's Mach services the core's alone.
- `--entitlements APP`: the same rules on a signed tree, read from its signatures (mac/release.sh runs it).
- Each Swift check (Tests/) compiled with the sources it checks, then run.
"""
from pathlib import Path
import os
import plistlib
import re
import subprocess
import sys

mac = Path(__file__).resolve().parent
out = mac / 'build/checks'
os.environ.setdefault('DEVELOPER_DIR', '/Applications/Xcode.app/Contents/Developer')
SANDBOX = 'com.apple.security.app-sandbox'
GROUPS = 'com.apple.security.application-groups'
KEYCHAIN = 'keychain-access-groups'
# Sparkle's installer services, which the core alone looks up: named after the host, Cera Mail (section 7, "Sparkle").
MACH_LOOKUP = 'com.apple.security.temporary-exception.mach-lookup.global-name'
NOTICE = 'Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG.'
failures = []


def entitlement_rules(kind, entitlements, where, host='$(CERA_ID)'):
    """Section 6's rules for one process's entitlements; `host` is Cera Mail's identifier, Sparkle's host."""
    def fail(text):
        failures.append(f'{where}: {text}')
    if entitlements.get(SANDBOX) is not True:
        fail('not sandboxed')
    if len(entitlements.get(GROUPS, [])) != 1:
        fail('not in exactly one App Group')
    network = sorted(key for key in entitlements if key.startswith('com.apple.security.network.'))
    keychain = entitlements.get(KEYCHAIN, [])
    if kind == 'core':
        # In Config/, the build setting project.yml sets to the core's identifier's group.
        if len(keychain) != 1 or not (keychain[0].endswith('.Core') or keychain[0] == '$(CERA_KEYCHAIN_GROUP)'):
            fail(f'the core holds {keychain}, not its own Keychain group alone')
        if network != ['com.apple.security.network.client', 'com.apple.security.network.server']:
            fail(f'the core has {network}, not network.client and network.server')
        wanted = [f'{host}-spks', f'{host}-spki']
        if entitlements.get(MACH_LOOKUP) != wanted:
            fail(f'the core may look up {entitlements.get(MACH_LOOKUP)}, not Sparkle\'s {wanted}')
    else:
        if MACH_LOOKUP in entitlements:
            fail('an app looks up Mach services: Sparkle is the core\'s alone')
        if keychain:
            fail(f'an app holds the Keychain groups {keychain}')
        wanted = ['com.apple.security.network.client'] if kind == 'mail' else []
        if network != wanted:
            fail(f'has {network or "no network entitlement"}, not {wanted or "none"}')


def source_checks():
    for kind, name in (('mail', 'Mail'), ('calendar', 'Calendar'), ('contacts', 'Contacts'), ('core', 'Core')):
        with open(mac / f'Config/{name}.entitlements', 'rb') as stream:
            entitlement_rules(kind, plistlib.load(stream), f'Config/{name}.entitlements')
        with open(mac / f'Config/{name}-Info.plist', 'rb') as stream:
            info = plistlib.load(stream)
        if info.get('CeraKind') != kind:
            failures.append(f'Config/{name}-Info.plist: CeraKind is not {kind}')
        if bool(info.get('LSUIElement')) != (kind == 'core'):
            failures.append(f'Config/{name}-Info.plist: LSUIElement wrong (only the core has no Dock icon)')
        sparkle = sorted(key for key in info if key.startswith('SU'))
        wanted = {'mail': ['SUEnableAutomaticChecks', 'SUFeedURL', 'SUPublicEDKey'],
                  'core': ['SUEnableInstallerLauncherService', 'SUPublicEDKey']}.get(kind, [])
        if sparkle != wanted:
            failures.append(f'Config/{name}-Info.plist: Sparkle\'s keys are {sparkle}, not {wanted}')


def notice_checks():
    """The non-affiliation notice: the apps' About shows the core's words (cera_wire::about::NOTICE), and each extension,
    which has no About of its own, carries it in its Info.plist."""
    about = (mac.parent / 'shared/cera-wire/src/about.rs').read_text()
    start = about.find('pub const NOTICE: &str = "')
    words = about[start:about.find('";', start)].split('"', 1)[-1] if start >= 0 else ''
    words = re.sub(r'\\\n', '', words).replace('\\"', '"')
    if not words.startswith(NOTICE):
        failures.append('shared/cera-wire/src/about.rs: About\'s words do not begin with the non-affiliation notice')
    for name in ('Share', 'DockTile'):
        with open(mac / f'Config/{name}-Info.plist', 'rb') as stream:
            if plistlib.load(stream).get('NSHumanReadableCopyright') != NOTICE:
                failures.append(f'Config/{name}-Info.plist: no non-affiliation notice')


def outside_checks():
    """Share and Services (docs/parity.md, "Share and Services"): the extension holds the sandbox alone, and takes text or
    one web address; Services' words are the core's; Cera Calendar names its Dock tile plug-in."""
    with open(mac / 'Config/Share.entitlements', 'rb') as stream:
        entitlements = plistlib.load(stream)
    if entitlements != {SANDBOX: True}:
        failures.append(f'Config/Share.entitlements: {sorted(entitlements)}, not the sandbox alone')
    with open(mac / 'Config/Share-Info.plist', 'rb') as stream:
        rule = plistlib.load(stream)['NSExtension']['NSExtensionAttributes']['NSExtensionActivationRule']
    # One web page may come with its address, so Safari's preprocessing script can hand over the page's title
    # (e80fa113); still no file.
    if sorted(rule) != ['NSExtensionActivationSupportsText', 'NSExtensionActivationSupportsWebPageWithMaxCount',
                        'NSExtensionActivationSupportsWebURLWithMaxCount'] \
            or rule['NSExtensionActivationSupportsWebURLWithMaxCount'] != 1 \
            or rule['NSExtensionActivationSupportsWebPageWithMaxCount'] != 1:
        failures.append('Config/Share-Info.plist: the share takes text or one web page and its address, and no file')
    core = (mac.parent / 'shared/cera-core/src/outside.rs').read_text()
    title = re.search(r'pub const SERVICE_TITLE: &str = "([^"]+)";', core)
    with open(mac / 'Config/Mail-Info.plist', 'rb') as stream:
        services = plistlib.load(stream).get('NSServices', [])
    words = [service['NSMenuItem']['default'] for service in services]
    if not title or words != [title.group(1)]:
        failures.append(f'Config/Mail-Info.plist: Services says {words}, the core {title and title.group(1)}')
    with open(mac / 'Config/Calendar-Info.plist', 'rb') as stream:
        if plistlib.load(stream).get('NSDockTilePlugIn') != 'CeraCalendarDockTile.docktileplugin':
            failures.append('Config/Calendar-Info.plist: no Dock tile plug-in named')


def signed_checks(app):
    app = Path(app)
    pieces = {'mail': app, 'calendar': app / 'Contents/Applications/Cera Calendar.app',
              'contacts': app / 'Contents/Applications/Cera Contacts.app',
              'core': app / 'Contents/Helpers/Cera.app'}
    with open(app / 'Contents/Info.plist', 'rb') as stream:
        host = plistlib.load(stream)['CFBundleIdentifier']
    for kind, bundle in pieces.items():
        signed = subprocess.run(['codesign', '-d', '--entitlements', '-', '--xml', str(bundle)],
                                capture_output=True, check=True).stdout
        entitlement_rules(kind, plistlib.loads(signed) if signed else {}, bundle.name, host)


def swift_checks():
    out.mkdir(parents=True, exist_ok=True)
    cases = {'frame': ['Shared/Frame/Tree.swift', 'Shared/Frame/Socket.swift', 'Shared/Frame/PeerCheck.swift',
                       'Tests/FrameChecks.swift'],
             'areas': ['Shared/States/AreaOrder.swift', 'Tests/AreasChecks.swift'],
             'composer': ['Mail/Composer/KeptText.swift', 'Tests/ComposerChecks.swift'],
             'video': ['Core/Meet/VideoToolboxCoders.swift', 'Tests/VideoChecks.swift']}
    for name, sources in cases.items():
        binary = out / name
        built = subprocess.run(['xcrun', 'swiftc', '-swift-version', '6', '-parse-as-library', '-module-name', 'Checks',
                                *sources, '-o', str(binary)], cwd=mac, capture_output=True, text=True)
        if built.returncode:
            failures.append(f'{name} did not build:\n{built.stdout}{built.stderr}')
            continue
        ran = subprocess.run([str(binary)], capture_output=True, text=True)
        print(ran.stdout, end='')
        if ran.returncode:
            failures.append(f'{name} failed:\n{ran.stderr}')


if len(sys.argv) == 3 and sys.argv[1] == '--entitlements':
    signed_checks(sys.argv[2])
elif len(sys.argv) == 1:
    source_checks()
    notice_checks()
    outside_checks()
    swift_checks()
else:
    sys.exit('usage: mac/check.py [--entitlements APP]')
for failure in failures:
    print('FAILED:', failure)
if failures:
    sys.exit(1)
print('entitlements and Info.plists: as section 6 says')
