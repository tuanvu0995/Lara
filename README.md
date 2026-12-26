# Lara

Lara is the web browser of MeoOS: a window of its own (`rust/browser`, a MeoOS or X11 window) around an engine
process, `lara-web` (`web/lara-web`), which runs WPE WebKit. How it is built, how the two talk and what works:
[docs/browser.md](docs/browser.md).

| Folder | What |
|---|---|
| `rust/browser`, `rust/browser-core` | the window: tabs, toolbar, address bar, the protocol to the engine |
| `web/lara-web` | the engine process, C with GLib and WPE WebKit |
| `tools/lara-*.sh`, `tools/lara-engine.py`, `tools/browser-senos.sh` | building the window, the engine process, Mesa and the engine tree |
| `tools/senos-steps`, `tools/ladder` | step programs that bring WebKit up on MeoOS one piece at a time |

MeoOS carries this repository as the submodule `lara`.

## Licence

Lara is under the same licence as WebKit's WebCore: the GNU Lesser General Public License, version 2.1 or (at
your option) any later version. See [COPYING](COPYING).
