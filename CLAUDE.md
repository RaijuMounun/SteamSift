# SteamSift

Windows app that proposes Steam library collections with rules, lets the user review them, and writes the result into Steam's collections. Tauri 2: Rust logic in `crates/steamsift-core`, thin shell in `src-tauri`, Svelte 5 frontend in `src/`. Public repo, MIT OR Apache-2.0.

- Read `docs/decisions.md` at the start of every conversation and after every context compaction. Record each decision there when it is made.
- Work follows `docs/milestones.md`. Every feature needs an approved spec in `docs/specs/` before code; ADRs go in `docs/adr/`. The user approves every spec and design.
- Never write to the user's real Steam files during development: work on copies (`tests/fixtures/steam/`, made by `cargo run -p make-fixtures`). A real write needs a backup first and the user's go-ahead.
- No code is copied from Repressurizer (GPLv3): read it to learn the approach, then write our own.
- Svelte 5 runes only: no `export let`, `$:`, `on:event`, stores for component state, or `createEventDispatcher`.
- Logic lives in `steamsift-core`, never in Tauri commands or Svelte components. Functions that touch Steam's files take the path from the caller.
- Before committing: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `npm run lint`, `npm run check`, `npm test`.
- Keep the main context small: send heavy reading to one subagent that writes its result to a file and returns a short summary.
