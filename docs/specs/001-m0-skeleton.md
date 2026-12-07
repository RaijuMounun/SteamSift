# Spec 001: M0 skeleton

- Status: **draft** (2026-12-07), waiting for the user's approval
- Milestone: M0 (`docs/milestones.md`)
- Based on: ADR 0001 (Tauri 2, Rust, Svelte 5). WinRice's layout and CI are the model; they are adapted to this project, not copied blindly.

## Goal

An empty but correctly structured app that starts on Windows. It has green CI and fixtures made from the real Steam files, so every later milestone starts on a tested base and never touches the user's real Steam data during development.

## 1. Repository layout

```
Cargo workspace (edition 2024, pinned toolchain in rust-toolchain.toml)
  crates/steamsift-core     plain Rust library, no Tauri dependency; all logic lives here
    steam                   finding Steam and accounts; parsing the cloud-storage files (M1)
    cache                   local SQLite cache (M1)
    sources                 Web API, Store API, family API clients (M1)
    rules, review           proposals and decisions (M3)
    write                   backup, preview, writing collections (M4)
  src-tauri                 thin shell: typed commands, window; no logic of its own
frontend (SvelteKit, static adapter, Svelte 5 + TypeScript) in src/
tests/fixtures/steam/       sanitized copies of real Steam files (section 3)
tools/                      developer scripts (the fixture maker)
```

- In M0 only the `steam` module exists. It holds the fixture parser that the done condition needs. The other modules are created by the milestones that need them.
- **Dependencies point one way:** `src-tauri` → `steamsift-core`.
- **System access goes through paths given by the caller.** The core never looks up the real Steam folder by itself in tests. Steam discovery (registry, `userdata`) is one function that the app calls and the tests replace with a fixture path.

## 2. Tooling

| Area | Choice |
|---|---|
| Rust | edition 2024, toolchain pinned as in WinRice; workspace lints: `unsafe_code = "deny"`, clippy `all` plus `unwrap_used` as warnings (tests may allow them locally) |
| Frontend | npm; SvelteKit with `adapter-static`; TypeScript strict; Svelte 5 runes only |
| Checks | `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --workspace --locked`, `svelte-check --fail-on-warnings`, ESLint with `eslint-plugin-svelte`, Vitest |
| Release profile | the same as WinRice: LTO, `panic = "abort"`, strip |
| Licence | **open question** (section 6) |

The project `CLAUDE.md` gets the Svelte rule: runes only, so no `export let`, `$:`, `on:event`, stores for component state, or `createEventDispatcher`.

## 3. Fixtures

- `tools/make-fixtures` is a small script. It copies `cloud-storage-namespace-1.json`, `cloud-storage-namespace-1.modified.json` and `cloud-storage-namespaces.json` from the user's Steam folder, reading them only and never writing to them.
- It **sanitizes** the copies. The account ID is replaced by a fake one. The lists of real collections are trimmed to a few appids each. Unrelated keys (`showcases`, `NewContentRollup_*`) are reduced to one example each.
- Every kind of entry the spike found is kept:
  - a normal collection;
  - a deleted collection (`is_deleted`);
  - `favorite` and `hidden`;
  - a dynamic collection with `filterSpec`;
  - an entry with and an entry without `conflictResolutionMethod`;
  - Turkish characters in a name.
- The fixtures are committed. The script is run again by hand when Steam's format changes.
- **Rule:** tests and development builds read only from fixtures or a temp copy. The real Steam folder is used only by the release app (from M1 on) and by the approved M4 write test.

## 4. Continuous integration

- **Requires a GitHub repository** (private). Creating it is an outward-facing step, so it waits for the user's go-ahead.
- GitHub Actions on `windows-latest`, on every push and pull request. It runs every check in section 2 and a `tauri build` (no installer upload).
- A red build blocks merging.

## 5. Done when

1. `npm run tauri dev` opens an empty SteamSift window on Windows 11.
2. `steamsift-core` has one real test: it parses the fixture `cloud-storage-namespace-1.json` and finds the expected collections, with the deleted ones marked as deleted. This proves the fixtures and the parser seam work.
3. Every check in section 2 passes locally and in CI.
4. The fixture maker has run once and its output is committed. The output contains no real account ID.

## 6. Open questions for the user

1. **Licence.** The repo is private and nothing is distributed, so a licence isn't needed yet. Options:
   - no licence for now, decided before any publishing;
   - GPLv3 now, which keeps the option of copying Repressurizer code open;
   - MIT OR Apache-2.0, like WinRice, which rules out copying GPL code.
2. **GitHub repository:** create `RaijuMounun/SteamSift` as private and push. Yes or no?
