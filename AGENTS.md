# Agent instructions (command-center)

This repo is a **personal command center TUI** (Rust). When you add, change, or remove user-visible behavior, **document it** in the same work — not as an optional follow-up.

## Documentation duty

1. **Update [docs/FEATURES.md](docs/FEATURES.md)** for every user-facing feature:
   - **What** it does (commands, keys, config fields).
   - **Why** it exists (problem solved, tradeoff, platform constraint).
   - **Where** it lives (module/file if non-obvious).
2. **Update [README.md](README.md)** when setup, CLI, or primary workflows change (keep README operational; keep FEATURES narrative + rationale).
3. Do **not** mark a feature task complete until FEATURES.md reflects it.

## What counts as a “feature”

- New or changed TUI keys, modes, or builtins (`:add`, add mode, etc.)
- CLI subcommands and flags
- Config schema (`favorites.toml` kinds and fields)
- Platform behavior (Windows launch, `.lnk` resolution, paste/drag-drop)
- Fuzzy search, completion, metadata fetch, executor behavior users depend on

## Style for FEATURES.md

- Prefer short sections with **What** / **Why** / **How** bullets.
- Record intentional limitations (e.g. “URL description fetched only on save, not in preview”) so we do not “fix” them by accident.
- Date or ordering is optional; group by area (TUI, CLI, config, platform).

## Code conventions

- Minimize scope; match existing Rust module layout (`src/add.rs`, `src/app.rs`, …).
- Windows-first; gate OS-specific code with `cfg(windows)` when needed.
- No commits unless the user asks.

## Pointer

Full feature catalog and rationales: **[docs/FEATURES.md](docs/FEATURES.md)**.