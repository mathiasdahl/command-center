# command-center

Windows-first command center TUI: fuzzy-search your favorite **folders**, **programs**, and **URLs** from a always-ready prompt.

**Feature list and rationale:** [docs/FEATURES.md](docs/FEATURES.md) (keep this updated when adding behavior). Agent/contributor notes: [AGENTS.md](AGENTS.md).

## Run

```bash
cargo run
cargo run -- --theme light
```

## Add favorites (CLI)

Config lives at `%APPDATA%\command-center\` (created on first run):

- `favorites.toml` — folders, programs, URLs
- `settings.toml` — `theme` = `dark` | `light` | `dracula` | `gruvbox` | `retro-orange` | `retro-green` (see [docs/FEATURES.md](docs/FEATURES.md#ui-themes))

```bash
# Folder
cargo run -- add folder C:\Users\mathias\prj --label Projects --description "Dev workspace"

# Program
cargo run -- add program "C:\path\app.exe" --args --flag --cwd C:\somewhere

# Windows shortcut (.lnk as-is — Store / UWP apps such as Slack)
cargo run -- add shortcut "C:\Users\you\Desktop\Slack.lnk"

# URL (fetches meta description unless you pass --description or --no-fetch)
cargo run -- add url https://doc.rust-lang.org/book/
cargo run -- add url example.com --description "My site" --no-fetch

cargo run -- list
cargo run -- rename home --label "User profile"
cargo run -- config-path
```

## Add favorites in the TUI

1. **Ctrl+N** or **`:add`** — enter add mode (`+ ›` prompt).
2. **Drag and drop** a shortcut, folder, or file from Explorer onto the terminal (Windows Terminal pastes the path).
3. **Ctrl+V** paste works the same way; dropping a `.lnk` resolves to the real program/folder when possible, otherwise saves as a **shortcut** favorite (launch the `.lnk` directly).
4. **Tab** completes filesystem paths while typing.
5. Type a **URL** (`https://…` or `example.com`) — page description is fetched on save when possible.
6. **Enter** saves, **Esc** cancels add mode.

Pasting a path/URL while in normal launch mode switches into add mode automatically.

## TUI keys

| Key | Action |
|-----|--------|
| Type | Fuzzy filter favorites |
| Enter | Launch selected (or save in add mode) |
| ↑ / ↓ | Move selection (launch mode) |
| Tab / Shift+Tab | Move selection; on a **folder**, cycle open-as (Explorer / cmd / PowerShell / WSL) |
| Ctrl+N | Add favorite mode |
| F2 | Rename highlighted favorite (label only) |
| F3 | Edit highlighted **program** (path, args, cwd, label) or **shortcut** (label, `.lnk` path) |
| Tab | Path completion (add mode); next field (edit mode) |
| Shift+Tab / BackTab | Previous field (edit mode) |
| Ctrl+Tab | Path completion (edit mode, path/cwd field) |
| Esc | Clear prompt / cancel add, rename, or edit |
| Ctrl+R | Reload config |
| Ctrl+T | Cycle UI theme (saved to `settings.toml`) |
| Ctrl+Q / Ctrl+C | Quit |

Builtins: `:help`, `:reload`, `:list`, `:config`, `:notepad`, `:add`, `:rename`, `:edit`, `:theme` · **F4** opens `favorites.toml` in Notepad

CLI: `command-center edit-config`

Program favorites added from a `.lnk` store the resolved executable, args, and working directory — use **F3** to change them without editing `favorites.toml`.

## Build release

```bash
cargo build --release
```

Binary: `target\release\command-center.exe`