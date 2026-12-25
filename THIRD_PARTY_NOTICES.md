# Third-party notices

Athena as a whole is licensed under the GNU General Public License v3.0 or later (`LICENSE`).
It contains code and text copied and adapted from the projects below, which remain under their
original licenses. Exact commits and the list of copied crates are in `vendor/SOURCES.md`. (The
vendored Zed crates and Zed's `async-task` fork were removed in Phase 9 CP9.1; GPUI now comes
from crates.io, below.)

| Source | What was copied | License | License text |
|---|---|---|---|
| [goose](https://github.com/aaif-goose/goose), © Block, Inc. and AAIF contributors | Agent steps, provider types, OpenAI-compatible provider (`crates/agent`, `crates/llm`) | Apache-2.0 | `licenses/Apache-2.0.txt` |
| [models.dev](https://github.com/sst/models.dev), © 2025 models.dev; data as bundled in goose's model catalog | A trimmed copy of the model metadata (context limits, prices, capabilities) for the providers we look up: `crates/llm/src/canonical/data/canonical_models.json` (made by `scripts/trim-model-registry.py`) | MIT | `licenses/MIT-models.dev.txt` |
| [GPUI Kit](https://github.com/longbridge/gpui-kit) (`gpui-component` 0.10.0), © Longbridge | Its menu (`PopupMenu`, the drop-down and right-click triggers), with the app's row height and radius: `crates/native/src/design/kit_menu/` | Apache-2.0 | `licenses/Apache-2.0.txt` |
| [python-environment-tools](https://github.com/microsoft/python-environment-tools), © Microsoft Corporation | Its uv, venv, virtualenv and conda locators, trimmed to Windows: `crates/core/src/python_env/pet/` (the thread details' Python environment search) | MIT | `licenses/MIT-python-environment-tools.txt` |
| [Hermes Agent](https://github.com/NousResearch/hermes-agent), © 2025 Nous Research | Prompt text (`prompts/`), bundled skills (`assets/skills/`), tool descriptions, approval patterns | MIT | `licenses/MIT-hermes-agent.txt` |

Files copied from these projects keep any copyright headers they had. Modified files are noted in
the commit history.

## The native app (`athena.exe`)

Ordinary dependencies from crates.io (not copied; versions are in `Cargo.lock`) and files bundled
in `crates/native/assets/`. The installer puts this file and the license texts in its `notices`
folder.

| Component | What it is | License | License text |
|---|---|---|---|
| [GPUI Kit](https://github.com/longbridge/gpui-kit) (`gpui-kit`, `gpui-base`, `gpui-component`, `gpui-kit-assets`), © Longbridge | The component library | Apache-2.0 | `licenses/Apache-2.0.txt` |
| [GPUI](https://github.com/zed-industries/zed) as the `gpui-pre*` snapshot crates, © Zed Industries, Inc. | The UI framework | Apache-2.0 | `licenses/Apache-2.0.txt` |
| [AccessKit](https://github.com/AccessKit/accesskit) | The accessibility tree | Apache-2.0 OR MIT | `licenses/Apache-2.0.txt` |
| [syntect](https://github.com/trishume/syntect) | Code highlighting | MIT | (its crate) |
| [Lucide](https://lucide.dev) icons, © Lucide Icons and Contributors; some derived from Feather, © Cole Bemis | The icons (through `gpui-kit-assets`) | ISC and MIT | `licenses/ISC-lucide.txt` |
| [Inter](https://github.com/rsms/inter), © The Inter Project Authors | The interface font (the variable builds; one static file for the taskbar badge) | SIL OFL 1.1 | `crates/native/assets/fonts/inter/OFL.txt` (installed: `notices/native/Inter-OFL.txt`) |
| The editor logos (`crates/native/assets/icons/editor-*.svg`: Zed, VS Code, VS Code Insiders, VSCodium, Cursor, File Explorer, IntelliJ IDEA, PyCharm, WebStorm, Rider, CLion, GoLand, RustRover, PhpStorm), from t3code's `Icons.tsx` and `JetBrainsIcons.tsx`, © T3 Tools Inc. The names and logos belong to their owners (Zed Industries, Microsoft, the VSCodium project, Anysphere, JetBrains). | The "Open in" button and menu of the thread details card | MIT (t3code's files) | `licenses/MIT-t3code.txt` |
| The Python logo (`crates/native/assets/icons/python.svg`), Zed's `python.svg` from its file icons, © Zed Industries, Inc. The logo is a trademark of the Python Software Foundation. | The Python row of the thread details card | GPL-3.0-or-later (this app's own license) | `LICENSE` |
| One theme, © 2014 GitHub Inc. (Zed's port of Atom's One) | A color theme | MIT | `crates/native/assets/themes/one/LICENSE` |
| Ayu theme, © 2016 Ike Ku | A color theme | MIT | `crates/native/assets/themes/ayu/LICENSE` |
| Delta theme (`crates/native/assets/themes/delta/delta.json`): interface colours sampled from Zed Industries' Delta; code and terminal colours from the One theme above | A color theme | None published: Delta is Zed Industries' product (delta.dev), not a released theme; the colours were sampled from its interface (`vendor/SOURCES.md`); the One colours are MIT | `crates/native/assets/themes/one/LICENSE` (the One colours) |

The layout of the native app follows t3code (MIT, © T3 Tools Inc.) as structure, sizes and colour
values; no code of it is included, except the short pieces of data and the editor logos named above
and the rule that sorts changed files into code, tests, mocks, generated files and docs
(`thread/change_kinds.rs`, written afresh from `changedFileKind.ts`'s lists).
