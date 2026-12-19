# Feature catalog

Living list of **what** command-center does and **why**. Agents and contributors must extend this file when adding or changing behavior (see [AGENTS.md](../AGENTS.md)).

---

## Dashboard TUI (launch mode)

**What**

- Full-screen ratatui UI: header, log pane, favorites list, bottom prompt. The middle area splits ~39% log / ~61% favorites so the list has more room than the log. The prompt shows a **reverse-video** block on the next character (or a highlighted space at end of line), like a typical terminal line editor.
- Type to **fuzzy-filter** favorites (nucleo-matcher over label, id, keywords, description, paths).
- With an **empty** prompt, favorites are ordered by **frecency** (launch count + recency); filtered results use fuzzy match first, frecency as tie-breaker.
- Each list row shows the **label**, optional **description**, and a muted subtitle (`folder · …`, `program · exe · args`, `url · …`, etc.). Program favorites include **arguments** (Windows-style quoting) when present.
- **Enter** launches the **highlighted** row (not always the first item).
- **↑ / ↓** move selection; **Tab** / **Shift+Tab** move selection for non-folders. **Esc** clears prompt. **Ctrl+R** reloads config. **Ctrl+Q / Ctrl+C** quit.

**Why**

- Goal is a persistent **command center**, not a one-shot launcher: always-on prompt + room for logs and future widgets.
- Fuzzy matching supports large lists without rigid prefixes.
- Selection must match launch target (see launch-by-index, not hard-coded index 0).
- Frequently and recently used items should surface first without manual pinning.

**Where**

- `src/app.rs`, `src/fuzzy.rs`, `src/usage.rs`

---

## Frecency ranking

**What**

- Each successful launch updates `%APPDATA%\command-center\usage.json` (per-favorite `count`, `last_used_secs`).
- Default list order: score = `count / (hours_since_last + 2)^1.2` (never-launched items sort by label at the bottom).
- While filtering, nucleo score wins; frecency breaks ties.

**Why**

- Matches launcher muscle memory: “the thing I always open” rises to the top without editing config.

**Where**

- `src/usage.rs`, recorded from `src/app.rs` after successful launch

---

## Favorites: folders, programs, URLs

**What**

- `favorites.toml` under `%APPDATA%\command-center\` (auto-created with Home + Projects examples).
- Kinds: `folder`, `program` (optional `args`, `cwd`), `shortcut` (Windows `.lnk` launched as-is), `url`.
- Default folder launch: **Explorer** on Windows (`xdg-open` elsewhere).
- `cmd /C start` for URLs and **program** launches on Windows (new window or console so CC’s TUI keeps its terminal); direct spawn elsewhere.

**Why**

- Single config models “places and things I open often” without separate apps per type.
- User config dir keeps repo clean and survives rebuilds.
- CC runs as a full-screen TUI in one console; console-mode tools (`emacs -nw`, etc.) must launch via `start` so they do not attach to that session.

**Where**

- `src/config.rs`, `src/executor.rs`, `favorites.example.toml`

---

## Folder open-as (Tab)

**What**

- With a **folder** favorite highlighted in launch mode, **Tab** cycles how **Enter** opens it: **Explorer** → **cmd.exe** → **PowerShell** → **WSL** → Explorer. Shells use `cmd /C start` with `/D` so they open in a **new** console window instead of reuse command-center’s terminal.
- **Shift+Tab** / **BackTab** cycles backward. The list subtitle and prompt status show `via …` for the current choice.
- **↑ / ↓** still change selection; switching rows resets folder open-as to Explorer for the new row.
- WSL: tries `wsl --cd` with the Windows path first; falls back to `/mnt/<drive>/…` (or `//server/share` for UNC) and an interactive bash.

**Why**

- The same folder bookmark often means “open in Explorer” or “drop into a shell here”; cycling avoids duplicating entries in `favorites.toml`.

**Where**

- `src/app.rs`, `src/executor.rs` (`FolderOpenAs`, `windows_path_to_wsl`)

---

## TUI rename mode

**What**

- **F2** or **`:rename`** from launch mode with a highlighted row enters rename mode.
- Prompt prefilled with the current label; **← / →** (and **Home** / **End**) move the edit cursor; **Backspace** / **Delete** edit at the cursor; **Enter** saves to `favorites.toml`, **Esc** cancels.
- Favorite **id** is not changed (launch usage in `usage.json` stays linked).

**Why**

- Display names drift (shortcut renames, clearer labels) without breaking stable ids or re-adding entries.

**Where**

- `src/app.rs`, `src/config.rs` (`set_favorite_label`)

---

## TUI edit program mode

**What**

- **F3** or **`:edit`** / **`:e`** from launch mode with a highlighted **program** or **shortcut** favorite enters edit mode (`= ›` prompt).
- Four fields (Tab / Shift+Tab): **label**, **path** (executable), **args** (optional; quote tokens with spaces), **cwd** (optional; empty = none). **← / →** move within the current field text.
- **Tab** / **Shift+Tab** (or **BackTab**) move between fields; **Ctrl+Tab** runs filesystem completion on path or cwd (same as add mode’s plain Tab).
- **Enter** validates and saves to `favorites.toml`; **Esc** cancels. Id and **description** / **keywords** are unchanged.
- Folder and URL favorites show a status message. **Shortcut** favorites edit **label** and **path** (to the `.lnk`) only.

**Why**

- Importing a `.lnk` stores target, args, and working directory in config — editing in CC adjusts launch behavior without touching the original shortcut or hand-editing TOML.
- Rename (F2) stays label-only; program launch details need a dedicated form.

**Where**

- `src/app.rs`, `src/edit.rs`, `src/config.rs` (`update_favorite_program`), `src/add.rs` (path/args resolution)

---

## CLI: add, list, config-path, edit-config, rename

**What**

- `command-center add folder|program|shortcut|url …`
- `command-center list`, `command-center config-path`, `command-center edit-config`
- `command-center rename <id> --label "New name"` (id from `list`)
- URL add: optional `--description`, `--no-fetch`; otherwise fetch page metadata.

**Why**

- Scriptable setup and automation; TUI is not required for bulk or CI-friendly config.
- URL descriptions aid fuzzy search and on-screen labels without hand-copying meta tags.

**Where**

- `src/cli.rs`, `src/metadata.rs`

---

## URL metadata fetch

**What**

- On **save** (CLI or TUI add), if URL has no description: HTTP GET, parse `meta description`, `og:description`, else `<title>`.
- **Preview** in add mode does **not** fetch (avoids network on every redraw).

**Why**

- Descriptions improve discoverability in the fuzzy list.
- Preview-only fetch would spam sites and slow the UI.

**Where**

- `src/metadata.rs`, `src/add.rs` (`CreateOptions.fetch_url_meta`)

---

## TUI add mode

**What**

- **Ctrl+N** or **`:add`** → add mode (`+ ›` prompt).
- **F2** or **`:rename`** / **`:rn`** → rename mode (`~ ›` prompt) for the **highlighted** favorite; changes **label** only (id unchanged for usage stats and config references).
- Paste/drop path or URL, or type manually; **Tab** path-completes; **Enter** saves; **Esc** cancels.
- Pasting something that looks like a path/URL in launch mode **enters add mode** automatically.
- Bracketed paste enabled for Windows Terminal drag-drop and Ctrl+V.
- `.lnk` shortcuts resolve to target program/folder (args/working dir when present) when the target is a normal path; label from shortcut filename.
- When a `.lnk` cannot be resolved (typical for **Store / UWP** desktop shortcuts, e.g. Slack from `shell:AppsFolder`), the favorite is stored as **`shortcut`** and Windows launches the `.lnk` file directly on Enter.

**Why**

- Drag-drop onto the terminal is the fastest way to add shortcuts on Windows (terminal injects quoted paths).
- Resolving `.lnk` stores the real target so favorites behave like “open this app,” not “open this file.”
- Some app shortcuts only encode a shell app id — there is no user-visible `.exe` to save. Keeping the `.lnk` path matches how Explorer launches them.
- Separate mode avoids accidental launch while typing a path; preview pane confirms before save.

**Where**

- `src/app.rs`, `src/add.rs`, `src/path_complete.rs`, `lnk` crate (Windows)

---

## Path tab completion (add mode)

**What**

- **Tab** cycles filesystem matches for partial paths; supports `~` for user profile.

**Why**

- Typing long Windows paths is error-prone; completion matches shell-like UX without embedding a full shell.

**Where**

- `src/path_complete.rs`

---

## Builtins

**What**

- `:help`, `:reload`, `:list`, `:config`, `:notepad` (`:np`, `:edit-config`, `:ec`), `:add`, `:rename`, `:edit`, `:theme` (and short aliases where defined).
- **F4** or **`:notepad`** opens `favorites.toml` in **Notepad** on Windows (`xdg-open` elsewhere). **`:config`** still only logs the file path.

**Why**

- Discoverability and config path without leaving the TUI.

**Where**

- `src/app.rs` (`run_builtin`)

---

## UI themes

**What**

- Built-in palettes (CC semantic mapping, not full terminal background themes): **`dark`** (default), **`light`**, **`dracula`**, **`gruvbox`**, **`retro-orange`**, **`retro-green`** (amber / green phosphor CRT-style accents).
- Persistent choice in `%APPDATA%\command-center\settings.toml` as `theme = "gruvbox"` (file created on first run).
- **`--theme <name>`** overrides `settings.toml` for that session only (TUI changes are not written to disk while this override is active).
- **Ctrl+T** cycles themes in order: dark → light → dracula → gruvbox → retro-orange → retro-green → dark. Saves to `settings.toml` unless you started with `--theme`.
- **`:theme`** cycles the same way; **`:theme dracula`** jumps to a named theme.
- Header shows the active theme id. **Ctrl+R** / **`:reload`** re-reads `settings.toml` and favorites (startup `--theme` still wins on reload).

**Why**

- Terminal background varies; palette names let you match Dracula/Gruvbox tabs without painting the whole screen.
- **`retro-orange`** / **`retro-green`** echo amber and green phosphor monitors while keeping the same semantic slots (launch vs add vs fuzzy highlight).
- Semantic colors (prompt prefix, fuzzy highlight, list selection) stay consistent across themes.
- Ctrl+T makes trying palettes fast; persistence means the next launch remembers your pick.

**How**

```toml
# %APPDATA%\command-center\settings.toml
theme = "dracula"
```

```bash
cargo run -- --theme gruvbox
```

**Where**

- `src/theme.rs`, wired from `src/app.rs` and `src/cli.rs`

---

## Module map (quick reference)

| Module | Responsibility |
|--------|----------------|
| `src/main.rs` | Entry: CLI vs TUI |
| `src/app.rs` | TUI loop, modes, drawing |
| `src/add.rs` | Parse targets, build favorites, save |
| `src/edit.rs` | Program favorite edit draft/validation |
| `src/cli.rs` | Clap commands |
| `src/config.rs` | Favorites TOML schema, paths |
| `src/theme.rs` | UI themes, `settings.toml` |
| `src/executor.rs` | OS launch |
| `src/fuzzy.rs` | Match ranking |
| `src/metadata.rs` | URL descriptions |
| `src/path_complete.rs` | Tab completion |
| `src/usage.rs` | Launch counts, frecency ranking |