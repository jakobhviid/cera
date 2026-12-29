#!/usr/bin/env python3
"""Check GNOME keys in docs/shortcuts.md against Cera's command tables and GTK bindings.

Doc-only keys are findings only when their row's Status claims GNOME works:
contains verified without unverified or "not built", or explicitly names GNOME as
verified. Mac-only, "not built" and other non-GNOME statuses are skipped and
counted below. A bound key that is a single letter (no Ctrl or Alt) is a finding
too: DESIGN.md, "Keyboard shortcuts", allows none.
"""

import argparse
import re
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs" / "shortcuts.md"
APPLICATION = ROOT / "linux" / "cera" / "src" / "application.rs"
APP_COMMANDS = ROOT / "shared" / "cera-core" / "src" / "shortcuts.rs"
LINUX = ROOT / "linux" / "cera" / "src"

CODE_TABLES = (
    ("Mail", "shared/cera-core/src/commands.rs"),
    ("Composer", "shared/cera-core/src/composer_commands.rs"),
    ("Calendar", "shared/cera-core/src/calendar_commands.rs"),
    ("Contacts", "shared/cera-core/src/contacts_commands.rs"),
)

# Files whose literal GTK bindings belong to one window. Other files can be
# shared by windows or only handle keys while a particular widget has focus.
LINUX_FILE_WINDOWS = {
    "application.rs": "Everywhere",
    "mail_window.rs": "Mail",
    "message_list.rs": "Mail",
    "conversation.rs": "Mail",
}
LINUX_DIRECTORY_WINDOWS = {
    "mail_window": "Mail",
    "composer": "Composer",
    "calendar": "Calendar",
    "contacts": "Contacts",
}

# Mail has two tables in the document. Everywhere is also a table, and holds
# the application-wide bindings from application.rs and APP_COMMANDS.
DOC_SECTIONS = {
    "Everywhere": ("Everywhere",),
    "Mail": ("Mail list and triage", "Reading"),
    "Composer": ("Composer",),
    "Calendar": ("Calendar",),
    "Contacts": ("Contacts",),
}

# Doc keys which are bound outside the command tables and the literal bindings
# read from application.rs and linux/cera/src/. The key is (window, key); the
# value is the reason it is allowed.
ALLOWLIST = {
    # GTK's own help and menu keys, outside Cera's command tables.
    ("Everywhere", "Ctrl+?"): "GTK help overlay key, not a Cera command.",
    ("Everywhere", "F10"): "GTK main-menu key, not a Cera command.",
    # GTK list and reading-view keys in Mail.
    ("Mail", "Ctrl+A"): "GTK list selection key, not a Cera command.",
    ("Mail", "Down"): "GTK list navigation, not a Cera command.",
    ("Mail", "Up"): "GTK list navigation, not a Cera command.",
    ("Mail", "Shift+Down"): "GTK list selection extension, not a Cera command.",
    ("Mail", "Shift+Up"): "GTK list selection extension, not a Cera command.",
    ("Mail", "Return"): "GTK list activation, not a Cera command.",
    ("Mail", "Space"): "WebKitGTK reading-view scrolling, not a Cera command.",
    ("Mail", "Shift+Space"): "WebKitGTK reading-view scrolling, not a Cera command.",
    ("Mail", "Menu"): "message_list.rs RowMenus::key handles the Menu key.",
    ("Mail", "Shift+F10"): "message_list.rs RowMenus::key handles Shift+F10.",
    ("Mail", "Escape"): "message_list.rs RowMenus::key clears the selection on Escape.",
    # Composer body, recipient, and attachment handlers.
    ("Composer", "BackSpace"): "composer/body.rs and recipients.rs handle text and token editing.",
    ("Composer", "Delete"): "composer/attachments.rs and recipients.rs handle token removal.",
    ("Composer", "Ctrl+."): "GTK text-view emoji input, not a Cera command.",
    ("Composer", "Ctrl+Shift+7"): "composer/body.rs digit_key handles numbered lists.",
    ("Composer", "Ctrl+Shift+8"): "composer/body.rs digit_key handles bulleted lists.",
    ("Composer", "Ctrl+V"): "GTK text-view paste, not a Cera command.",
    ("Composer", "Ctrl+Z"): "The Mail window's undo binding is outside composer_commands.",
    ("Composer", "Down"): "composer/recipients.rs handles suggestion navigation.",
    ("Composer", "Up"): "composer/recipients.rs handles suggestion navigation.",
    ("Composer", "Page Down"): "composer/recipients.rs handles suggestion navigation.",
    ("Composer", "Page Up"): "composer/recipients.rs handles suggestion navigation.",
    ("Composer", "Return"): "composer/recipients.rs accepts suggestions and opens a focused token's person popover; body.rs handles list Return.",
    ("Composer", "Left"): "composer/recipients.rs handles token navigation.",
    ("Composer", "Right"): "composer/recipients.rs handles token navigation.",
    ("Composer", "Menu"): "composer/recipients.rs opens the token menu.",
    ("Composer", "Shift+F10"): "composer/recipients.rs opens the token menu.",
    ("Composer", "Space"): "composer/recipients.rs token_key opens a person's popover on a focused token.",
    ("Composer", "Tab"): "composer/body.rs handles list indentation.",
    ("Composer", "Shift+Tab"): "composer/body.rs handles list outdentation.",
    ("Composer", "Shift+Return"): "composer/body.rs inserts a line break.",
    # Calendar grid, form, and view handlers outside calendar_commands.rs.
    ("Calendar", "Ctrl+Page Down"): "calendar/mod.rs binds win.next-view.",
    ("Calendar", "Ctrl+Page Up"): "calendar/mod.rs binds win.previous-view.",
    ("Calendar", "Ctrl+Return"): "calendar/form.rs and properties.rs handle saving.",
    ("Calendar", "Ctrl+S"): "calendar/form.rs and properties.rs handle saving.",
    ("Calendar", "Escape"): "GTK dialog and calendar search Escape handling.",
    ("Calendar", "Home"): "calendar/mod.rs binds win.today in the grid.",
    ("Calendar", "Page Down"): "calendar/mod.rs binds win.next in the grid.",
    ("Calendar", "Page Up"): "calendar/mod.rs binds win.previous in the grid.",
    ("Calendar", "Return"): "calendar/edit.rs slot_key creates an event.",
    ("Calendar", "Up"): "calendar/edit.rs slot_key chooses or moves a time.",
    ("Calendar", "Down"): "calendar/edit.rs slot_key chooses or moves a time.",
    ("Calendar", "Left"): "calendar/edit.rs slot_key chooses or moves a time.",
    ("Calendar", "Right"): "calendar/edit.rs slot_key chooses or moves a time.",
    ("Calendar", "Shift+Up"): "calendar/edit.rs slot_key shortens or lengthens a time.",
    ("Calendar", "Shift+Down"): "calendar/edit.rs slot_key shortens or lengthens a time.",
    ("Calendar", "Tab"): "GTK focus navigation in the calendar grid.",
    ("Calendar", "Shift+Tab"): "GTK focus navigation in the calendar grid.",
    ("Calendar", "Space"): "GTK button activation for calendar rows.",
    # Contact form handlers outside contacts_commands.rs.
    ("Contacts", "Ctrl+Return"): "contacts/edit.rs handles save-contact.",
    ("Contacts", "Ctrl+S"): "contacts/edit.rs handles save-contact.",
    ("Contacts", "Escape"): "contacts/edit.rs handles cancel-edit.",
}

MODIFIER_NAMES = {"Control": "Ctrl", "Ctrl": "Ctrl", "Alt": "Alt", "Shift": "Shift"}
MODIFIER_ORDER = {"Ctrl": 0, "Alt": 1, "Shift": 2}
KEY_NAMES = {
    "Backspace": "BackSpace",
    "BackSpace": "BackSpace",
    "Page_Up": "Page Up",
    "Page_Down": "Page Down",
    "Page Up": "Page Up",
    "Page Down": "Page Down",
    "apostrophe": "'",
    "bracketleft": "[",
    "bracketright": "]",
    "comma": ",",
    "period": ".",
    "plus": "plus",
    "minus": "minus",
    "equal": "equal",
}

# A modified key can be a letter, a digit, a named key, or punctuation. Bare
# keys are named keys only, which keeps ordinary words in parentheses out.
NAMED_KEY = (
    r"(?:Page[ _](?:Up|Down)|KP_Enter|Back[Ss]pace|Return|Delete|Escape|"
    r"F[0-9]+|Up|Down|Left|Right|Home|End|Menu|Space|Tab|Insert|"
    r"plus|minus|equal|comma|period|apostrophe|bracketleft|bracketright)"
)
PUNCTUATION_KEY = r"(?:\+|'|\[|\]|\.|,|\?|=|\\|;|-)"
MODIFIED_KEY = rf"(?P<mods>(?:(?:Ctrl|Control|Alt|Shift)\+)+)(?P<modified>{NAMED_KEY}|[A-Za-z0-9]|{PUNCTUATION_KEY})(?![A-Za-z0-9_])"
BARE_NAMED_KEY = (
    r"(?:Page[ _](?:Up|Down)|KP_Enter|Back[Ss]pace|Return|Delete|Escape|"
    r"F[0-9]+|Up|Down|Left|Right|Home|End|Menu|Space|Tab|Insert)"
)
BARE_KEY = rf"(?P<bare>{BARE_NAMED_KEY})(?![A-Za-z0-9_])"
DOC_KEY = re.compile(MODIFIED_KEY + "|" + BARE_KEY)

DOC_RANGE = re.compile(
    r"(?P<first>(?:(?:Ctrl|Control|Alt|Shift)\+)+\d+)\s+to\s+"
    r"(?P<last>(?:(?:Ctrl|Control|Alt|Shift)\+)+\d+)"
)
DOC_SHORTHAND = re.compile(
    r"(?P<first>(?:(?:Ctrl|Control|Alt|Shift)\+)+\d+)"
    r"(?P<rest>(?:\s*,\s*\d+)+)"
)


def normalise_key(key):
    """Put a key name in the spelling used by the document."""
    key = KEY_NAMES.get(key, key)
    if len(key) == 1 and key.isalpha():
        key = key.upper()
    return key


def normalise_accelerator(accelerator):
    """Convert a GTK accelerator to Ctrl+Alt+Shift+Key form."""
    accelerator = accelerator.strip()
    modifiers = []
    while accelerator.startswith("<"):
        end = accelerator.find(">")
        if end < 0:
            raise ValueError(f"bad accelerator {accelerator!r}")
        modifier = accelerator[1:end]
        if modifier not in MODIFIER_NAMES:
            raise ValueError(f"unknown modifier in {accelerator!r}")
        modifiers.append(MODIFIER_NAMES[modifier])
        accelerator = accelerator[end + 1 :]
    if not accelerator:
        raise ValueError("accelerator has no key")
    modifiers = sorted(set(modifiers), key=MODIFIER_ORDER.__getitem__)
    return "+".join(modifiers + [normalise_key(accelerator)])


def doc_parts(expression):
    """Return (modifiers, key) for one doc key expression."""
    match = DOC_KEY.fullmatch(expression)
    if not match or not match.group("mods"):
        return None
    modifiers = [MODIFIER_NAMES[name] for name in re.findall(r"Ctrl|Control|Alt|Shift", match.group("mods"))]
    modifiers = sorted(set(modifiers), key=MODIFIER_ORDER.__getitem__)
    key = match.group("modified")
    if key == "+":
        key = "plus"
    elif key == "-":
        key = "minus"
    elif key == "=":
        key = "equal"
    return tuple(modifiers), normalise_key(key)


def doc_key_text(parts):
    modifiers, key = parts
    return "+".join(list(modifiers) + [key])


def expand_doc_ranges(cell):
    """Expand numeric ranges such as Ctrl+1 to Ctrl+4."""
    def replace(match):
        first = doc_parts(match.group("first"))
        last = doc_parts(match.group("last"))
        if not first or not last or first[0] != last[0]:
            return match.group(0)
        if not first[1].isdigit() or not last[1].isdigit():
            return match.group(0)
        start, end = int(first[1]), int(last[1])
        if end < start or end - start > 99:
            return match.group(0)
        return ", ".join(doc_key_text((first[0], str(number))) for number in range(start, end + 1))

    return DOC_RANGE.sub(replace, cell)


def expand_doc_shorthand(cell):
    """Expand Ctrl+Alt+1, 2, 3 to three complete key expressions."""
    def replace(match):
        parts = doc_parts(match.group("first"))
        if not parts:
            return match.group(0)
        modifiers, _ = parts
        prefix = "+".join(modifiers) + "+" if modifiers else ""
        numbers = re.findall(r"\d+", match.group("rest"))
        return ", ".join([match.group("first")] + [prefix + number for number in numbers])

    return DOC_SHORTHAND.sub(replace, cell)


def doc_keys(cell):
    """Read key-shaped tokens, ignoring none and parenthetical prose."""
    cell = expand_doc_shorthand(expand_doc_ranges(cell))
    keys = set()
    for match in DOC_KEY.finditer(cell):
        if match.group("mods"):
            parts = doc_parts(match.group(0))
            if parts:
                keys.add(doc_key_text(parts))
        else:
            keys.add(normalise_key(match.group("bare")))
    return keys


def gnome_claimed(status):
    """Whether a row's Status claims that its GNOME key works."""
    status = status.lower()
    if "unverified" in status or "not built" in status:
        return False
    if re.search(r"\bgnome\b[^;]*\bverified\b|\bverified\b[^;]*\bgnome\b", status):
        return True
    # Mac-only verification says nothing about GNOME.
    if "mac verified" in status:
        return False
    return "verified" in status


def command_blocks(text, marker="pub const COMMANDS", block="Definition"):
    """Yield the blocks in a Rust command table."""
    start = text.index(marker)
    start = text.index("= &[", start) + len("= &[")
    end = text.index("\n];", start)
    table = text[start:end]
    pattern = rf"(?m)^    {re.escape(block)} \{{"
    starts = [match.start() for match in re.finditer(pattern, table)]
    for index, start in enumerate(starts):
        end = starts[index + 1] if index + 1 < len(starts) else len(table)
        yield table[start:end]


def rust_strings(text):
    return re.findall(r'"((?:\\.|[^"\\])*)"', text)


def command_title(block, name):
    """Get a display title where the Rust table has a static one."""
    command = re.search(r'\.\.command\("[^"]+",\s*"([^"]+)"', block)
    if command:
        return command.group(1)
    title_at = block.find("title:")
    if title_at < 0:
        return name
    expression = block[title_at + len("title:") :]
    next_field = re.search(r"\n\s+(?:places|mac|linux|aliases|name):", expression)
    if next_field:
        expression = expression[: next_field.start()]
    for pattern in (r'plain\("([^"]+)"\)', r'format!\("([^"]+)"', r'Some\("([^"]+)"\)'):
        match = re.search(pattern, expression)
        if match:
            return match.group(1)
    strings = rust_strings(expression)
    return strings[0] if strings else name


def read_command_tables():
    """Return code keys and their command titles, grouped by window."""
    code = {window: defaultdict(set) for window, _ in CODE_TABLES}
    for window, relative in CODE_TABLES:
        text = (ROOT / relative).read_text(encoding="utf-8")
        for block in command_blocks(text):
            name_match = re.search(r'\bname:\s*"([^"]+)"', block)
            if name_match:
                name = name_match.group(1)
            else:
                command = re.search(r'\.\.command\("([^"]+)"', block)
                if not command:
                    raise ValueError(f"{relative}: Definition has no name")
                name = command.group(1)
            linux = re.search(r"\blinux:\s*&\[(.*?)\]", block, re.DOTALL)
            if not linux and "..command" not in block:
                raise ValueError(f"{relative}: {name} has no linux field")
            title = command_title(block, name)
            accelerators = rust_strings(linux.group(1)) if linux else []
            for accelerator in accelerators:
                code[window][normalise_accelerator(accelerator)].add(title)
    return code


def read_application_keys():
    """Return application accelerators from application.rs and APP_COMMANDS."""
    text = APPLICATION.read_text(encoding="utf-8")
    keys = defaultdict(set)
    pattern = re.compile(r'set_accels_for_action\(\s*"([^"]+)"\s*,\s*&\[(.*?)\]\s*\)', re.DOTALL)
    for match in pattern.finditer(text):
        action = match.group(1)
        for accelerator in rust_strings(match.group(2)):
            keys[normalise_accelerator(accelerator)].add(action)

    text = APP_COMMANDS.read_text(encoding="utf-8")
    for block in command_blocks(text, "pub const APP_COMMANDS", "AppCommand"):
        title = re.search(r'\btitle:\s*"([^"]+)"', block)
        linux = re.search(r"\blinux:\s*&\[(.*?)\]", block, re.DOTALL)
        if not linux:
            continue
        name = title.group(1) if title else "application command"
        # Constants such as SHORTCUTS_KEY are not literal accelerators. The
        # existing allowlist covers the shortcuts dialog key.
        for accelerator in rust_strings(linux.group(1)):
            keys[normalise_accelerator(accelerator)].add(name)
    return keys


def literal_accelerator(value):
    """Whether value is a key-shaped literal that can be a GTK binding."""
    rest = value.strip()
    modified = False
    while rest.startswith("<"):
        end = rest.find(">")
        if end < 0 or rest[1:end] not in MODIFIER_NAMES:
            return False
        modified = True
        rest = rest[end + 1 :]
    if not rest:
        return False
    if modified:
        shape = rf"(?:{NAMED_KEY}|[A-Za-z0-9]|{PUNCTUATION_KEY})"
    else:
        shape = rf"(?:{BARE_NAMED_KEY}|{PUNCTUATION_KEY})"
    return re.fullmatch(shape, rest) is not None


def read_linux_keys(code, application):
    """Add literal GTK bindings from files owned by one window."""
    accels_pattern = re.compile(r'set_accels_for_action\(\s*"([^"]+)"\s*,\s*&\[(.*?)\]\s*\)', re.DOTALL)
    direct_pattern = re.compile(r'ShortcutTrigger::parse_string\(\s*"([^"]+)"\s*\)')
    loop_pattern = re.compile(r"\bfor\s+[^\n]+?\s+in\s+\[(.*?)\]", re.DOTALL)
    plain_array = re.compile(r'(?:\s*"(?:\\.|[^"\\])*"\s*,?)*')

    for path in sorted(LINUX.rglob("*.rs")):
        relative = path.relative_to(LINUX).as_posix()
        if relative in LINUX_FILE_WINDOWS:
            window = LINUX_FILE_WINDOWS[relative]
        else:
            window = LINUX_DIRECTORY_WINDOWS.get(relative.split("/", 1)[0])
        if window is None:
            continue
        text = path.read_text(encoding="utf-8")
        target = application if window == "Everywhere" else code[window]

        def add(accelerator, title):
            if literal_accelerator(accelerator):
                target[normalise_accelerator(accelerator)].add(title)

        for match in accels_pattern.finditer(text):
            for accelerator in rust_strings(match.group(2)):
                add(accelerator, match.group(1))

        for match in direct_pattern.finditer(text):
            following = text[match.end() : match.end() + 600]
            action = re.search(r'NamedAction::new\(\s*"([^"]+)"', following)
            add(match.group(1), action.group(1) if action else "shortcut")

        # Shortcut loops often keep the literals in an array and pass the loop
        # variable to parse_string. Tuple arrays also carry the action name.
        for match in loop_pattern.finditer(text):
            following = text[match.end() : match.end() + 1000]
            if "parse_string" not in following:
                continue
            items = match.group(1)
            pairs = re.findall(r'\(\s*"([^"]+)"\s*,\s*"([^"]+)"\s*\)', items)
            if pairs:
                for accelerator, action in pairs:
                    add(accelerator, action)
                continue
            if not plain_array.fullmatch(items):
                continue
            action = re.search(r'NamedAction::new\(\s*"([^"]+)"', following)
            title = action.group(1) if action else "shortcut"
            for accelerator in rust_strings(items):
                add(accelerator, title)


def read_doc():
    """Return doc keys and their row titles, grouped by window."""
    doc = {window: defaultdict(set) for window in DOC_SECTIONS}
    section_window = {
        section: window for window, sections in DOC_SECTIONS.items() for section in sections
    }
    current = None
    for line in DOC.read_text(encoding="utf-8").splitlines():
        if line.startswith("### "):
            current = line[4:].strip()
            continue
        if current not in section_window or not line.lstrip().startswith("|"):
            continue
        cells = [cell.strip() for cell in line.strip().strip("|").split("|")]
        if len(cells) != 5 or cells[0] == "Command":
            continue
        if all(set(cell) <= {"-", ":"} for cell in cells):
            continue
        window = section_window[current]
        if cells[1].strip().lower().startswith("none"):
            continue
        for key in doc_keys(cells[1]):
            doc[window][key].add((cells[0], cells[4]))
    return doc


def titles(mapping, key):
    return ", ".join(sorted(mapping[key]))


def doc_titles(rows):
    return ", ".join(sorted(title for title, _ in rows))


def findings(code, application, doc):
    """Return key problems and the number of unbuilt doc keys."""
    problems = []
    not_built = set()
    global_doc = set(doc["Everywhere"])
    all_code = set(application)
    for keys in code.values():
        all_code.update(keys)

    def doc_problem(window, key):
        rows = doc[window][key]
        claimed = [row for row in rows if gnome_claimed(row[1])]
        if not claimed:
            not_built.add((window, key))
            return None
        if (window, key) in ALLOWLIST:
            return None
        return f"{window}: doc key {key} has no code binding ({doc_titles(claimed)})"

    # Application bindings are global, so check them against Everywhere once.
    for key in sorted(set(application) - global_doc):
        problems.append(f"Everywhere: code key {key} is not in the doc ({titles(application, key)})")
    for key in sorted(global_doc - all_code):
        problem = doc_problem("Everywhere", key)
        if problem:
            problems.append(problem)

    for window, _ in CODE_TABLES:
        # Global doc keys count for code keys in a window, but are reported
        # only in Everywhere rather than repeated in every window.
        documented = set(doc[window]) | global_doc
        for key in sorted(set(code[window]) - documented):
            problems.append(f"{window}: code key {key} is not in the doc ({titles(code[window], key)})")

        bound = set(code[window]) | set(application)
        for key in sorted(set(doc[window]) - bound):
            problem = doc_problem(window, key)
            if problem:
                problems.append(problem)
    return problems, len(not_built)


def single_letters(code, application):
    """Return a finding for each bound key that is a letter with no Ctrl or Alt."""
    problems = []
    for window, keys in [("Everywhere", application)] + list(code.items()):
        for key in sorted(keys):
            parts = key.split("+")
            letter = parts[-1]
            held = {"Ctrl", "Alt"} & set(parts[:-1])
            if len(letter) == 1 and letter.isalpha() and not held:
                problems.append(f"{window}: code key {key} is a single letter ({titles(keys, key)})")
    return problems


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="exit 1 when the doc and code differ")
    args = parser.parse_args()
    try:
        code = read_command_tables()
        application = read_application_keys()
        read_linux_keys(code, application)
        doc = read_doc()
        problems, not_built = findings(code, application, doc)
        problems += single_letters(code, application)
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        return 2
    summary = f"{not_built} keys documented for features not built yet"
    if not args.check:
        for problem in problems:
            print(problem)
        print(summary)
        if not problems:
            print("shortcuts match")
        return 0
    if problems:
        for problem in problems:
            print(problem, file=sys.stderr)
        print(summary, file=sys.stderr)
        return 1
    print(summary)
    print("shortcuts match")
    return 0


if __name__ == "__main__":
    sys.exit(main())
