#!/usr/bin/env python3
"""Generates Rust bindings for the few hub IPC messages that the browser uses.

Ladybird's own IPC generator does the encoding. This script only chooses the messages, cuts
trailing fields that the prototype never reads (the Rust decoder ignores unread bytes, as C++
does), and picks the type declarations that the chosen messages need.

It also writes the system theme that the hub asks for with each new view, built from Ladybird's
default theme in the layout of Gfx::SystemTheme.

Usage: gen_bindings.py <ladybird source root> <output directory>
"""

import hashlib
import io
import re
import sys

from pathlib import Path

# The protocol files of the pinned release (rust/browser-core/src/version.rs). Another release has other
# message numbers or another theme layout, and nothing else at build time would notice.
PINNED_FILES = {
    "Services/Hub/HubServer.ipc":
        "d6b8d9a3038eb58f22987ea4794483402092d01c6a14b806266e4229a143d743",
    "Services/Hub/HubClient.ipc":
        "238ce991c901da434b0789587ba694ace1a3a08427be133c3c44e37a9b29aebc",
    "Libraries/LibGfx/SystemTheme.h":
        "6f066332163b116298c374258057def54b69485b4fd8c5a5376f6cc15f520892",
}

# UI -> hub.
SEND = {
    "initialize",
    "create_view",
    "ui_did_start",
    "view_reload",
    "view_stop_loading",
    "destroy_view",
    "view_alert_closed",
    "view_confirm_closed",
    "view_prompt_closed",
    "view_select_dropdown_closed",
    "view_authentication_closed",
    "view_date_picker_closed",
    "active_view_changed",
    "view_load",
    "view_set_viewport",
    "view_set_has_system_focus",
    "view_set_system_visibility_state",
    "view_set_presents_from_cpu_memory",
    "view_traverse_the_history_by_delta",
    "view_enqueue_mouse_event",
    "view_enqueue_key_event",
    "release_backing_store",
    "view_copy_selection",
    "view_cut_selection",
    "view_paste",
    "view_select_all",
    "view_answer",
    "answer_clipboard_text",
    "answer_clipboard_item",
    "view_download_url",
    "cancel_download",
    "retry_download",
    "remove_inactive_download",
}

# Hub -> UI: message name -> how many leading fields to decode.
RECEIVE = {
    "view_install_backing_stores": 4,
    "view_add_backing_stores": 3,
    "view_present_backing_store": 4,
    "view_title_change": 2,
    "view_url_change": 2,
    "view_loading_state_change": 2,
    "view_load_finish": 2,
    "view_load_start": 1,
    "view_crash_overlay_state_change": 2,
    "view_open_new_view": 2,
    "view_close": 1,
    "view_state_changed": 2,
    "view_top_level_navigation_commit": 2,
    "view_link_hover": 2,
    "view_link_unhover": 1,
    "view_request_alert": 1,
    "view_request_confirm": 1,
    "view_request_prompt": 1,
    "view_request_select_dropdown": 2,
    "view_request_authentication": 2,
    "view_request_date_picker": 1,
    "app_set_clipboard_text": 2,
    "app_insert_clipboard_item": 1,
    "app_read_clipboard_text": 2,
    "app_read_clipboard_item": 1,
    "view_request_paste_confirmation": 2,
    "view_request_context_menu": 2,
    "download_added": 1,
    "download_updated": 1,
    "download_removed": 1,
}

# Responses: message name -> how many leading fields to decode.
RESPONSE_FIELDS = {"initialize": 0, "create_view": 1}

# Declarations replaced by hand-written types in src/ipc_types.rs.
HAND_WRITTEN = {
    "Hub::ViewState",
    "Hub::InitialState",
    "Hub::UIInfo",
    "Web::Clipboard::SystemClipboardItem",
    "WebView::ContextMenuRequest",
    "Hub::DownloadState",
}


def system_theme(root):
    """The bytes of Gfx::SystemTheme: a BGRA color per role, then a byte per flag. Role 0 is NoRole."""
    header = (root / "Libraries/LibGfx/SystemTheme.h").read_text()
    theme = (root / "Base/res/themes/Default.ini").read_text()
    values = dict(line.split("=", 1) for line in theme.splitlines() if "=" in line)

    def roles(kind):
        macro = header.split(f"#define ENUMERATE_{kind}_ROLES(C)")[1].split("\n\n")[0]
        return ["NoRole", *re.findall(r"C\((\w+)\)", macro)]

    named = {"black": "#000000", "white": "#ffffff", "blue": "#0000ff"}

    def bgra(value):
        value = named.get(value, value)[1:]
        red, green, blue = bytes.fromhex(value[:6])
        alpha = int(value[6:] or "ff", 16)
        return bytes([blue, green, red, alpha])

    data = b"".join(bgra(values.get(role, "black")) for role in roles("COLOR"))
    data += bytes(values.get(role) == "true" for role in roles("FLAG"))
    return data.ljust((len(data) + 3) // 4 * 4, b"\0")


def check_release(root):
    for name, expected in PINNED_FILES.items():
        path = root / name
        if not path.is_file():
            sys.exit(f"{path} is missing: link ladybird-source to the source of the pinned release (docs/browser.md)")
        if hashlib.sha256(path.read_bytes()).hexdigest() != expected:
            sys.exit(f"{name} is not the file of the pinned Ladybird release (docs/browser.md)")


def main():
    root = Path(sys.argv[1]).resolve()
    check_release(root)
    sys.path.insert(0, str(root))
    from Meta.Generators import generate_ipc_definitions as ipc

    declarations = {}
    for path in sorted([*root.glob("Libraries/**/*.ipc"), *root.glob("Services/Hub/*.ipc")]):
        for declaration in ipc.parse(path.read_text()).declarations:
            declarations[declaration.name] = declaration

    endpoints = []
    used_types = []
    found = set()
    for file_name, is_server in (("HubServer.ipc", True), ("HubClient.ipc", False)):
        document = ipc.parse((root / "Services/Hub" / file_name).read_text())
        endpoint = document.endpoints[0]
        for message in endpoint.messages:
            if is_server and message.name in SEND:
                message.attributes.append("RustSender")
                if message.name in RESPONSE_FIELDS:
                    message.outputs = message.outputs[: RESPONSE_FIELDS[message.name]]
            elif not is_server and message.name in RECEIVE:
                message.attributes.append("RustReceiver")
                message.inputs = message.inputs[: RECEIVE[message.name]]
            else:
                continue
            found.add(message.name)
            used_types += [p.type for p in message.inputs + message.outputs]
        endpoints.append(endpoint)

    missing = (SEND | set(RECEIVE)) - found
    if missing:
        raise RuntimeError(f"Messages not in this Ladybird version: {sorted(missing)}")

    # Follow the field types of the used declarations.
    selected = []
    seen = set()
    while used_types:
        type_name = used_types.pop()
        for name in re.findall(r"\w+(?:::\w+)+", type_name):
            if name in seen or name in HAND_WRITTEN:
                continue
            seen.add(name)
            declaration = declarations.get(name)
            if declaration is None:
                continue  # Hand-written; the Rust compiler reports it if it is not.
            selected.append(declaration)
            if declaration.kind != "enum":
                used_types += [member.type for member in declaration.members]

    out = io.StringIO()
    ipc.build_rust(out, ipc.Document(declarations=sorted(selected, key=lambda d: d.name), endpoints=endpoints))
    output = Path(sys.argv[2])
    (output / "ipc.rs").write_text(out.getvalue())
    (output / "system_theme.bin").write_bytes(system_theme(root))
    print("hand-written types needed:", ", ".join(sorted((seen - set(declarations)) | HAND_WRITTEN)), file=sys.stderr)


if __name__ == "__main__":
    main()
