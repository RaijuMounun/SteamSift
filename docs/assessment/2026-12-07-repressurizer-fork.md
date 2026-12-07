# Repressurizer fork assessment (2026-12-07)

Source: Repressurizer at commit 2745f88 (2026-12-04), read statically only. Nothing was built or run. Paths below are relative to the clone root. Effort numbers are my estimates for a student working part-time, not measurements.

## Verdict

**Borrow modules, build SteamSift fresh.** Do not fork.

| Option | Rough effort | Main risk |
|---|---|---|
| Fork and strip | 3-4 weeks to understand, delete extras and untangle `App.tsx`, then a rewrite of the load path anyway | Inherits a 100k-line codebase you did not write; speed requirement fights the architecture |
| Fresh build, borrowing 2-3 modules | 4-6 weeks to the same feature set | You own every line, but write the review queue and data layer yourself |

Strongest reasons:
1. The load model is the opposite of SteamSift's top requirement: the whole library loads first, behind a full-page loading screen.
2. The code to keep is small. The real value is the collection writer, the Steam file readers and the family fetch (about 3-4k lines). The remaining ~95k lines are extras and glue.
3. One maintainer produced about 100k lines in 3 months, with no tests of the UI beyond mocked Playwright. A fork means maintaining that alone.

## Architecture

- Layers, per `docs/development/architecture.md:3-11`: React components, Zustand stores plus `src/lib` helpers, typed Tauri command wrappers, Rust commands, Steam files and HTTP.
- Size: Rust about 26k lines (`src-tauri/` plus `packages/rust`), TS/TSX about 75k lines (`src`, `tests`).
- Rust module list is flat and public: `src-tauri/src/lib.rs:1-20` (api, mcp, automation, categorizer, hltb, gg_deals, steam, updater and others). `steam/` is the clean part: `collections.rs`, `local_library.rs`, `detector.rs`, `api/family.rs`, `api/details.rs`.
- Frontend has about 65 stores in `src/stores/`. Boundaries between them are weak. `src/App.tsx` is 1431 lines and orchestrates library reload, offline mode, updates, tray, onboarding, automation and the inbox (`App.tsx:691-826`).
- Three extra binaries sit in the same crate: `src-tauri/src/bin/repressurizer-cli.rs` (1097 lines), `repressurizer-mcp.rs`, `repressurizer-sam.rs` (`src-tauri/Cargo.toml:14-21`).

## Quality

- Tests: about 196 Rust `#[test]` markers and about 100 vitest files with about 540 `it/test(` calls. 23 Playwright specs in `tests/e2e/` run against a Tauri mock (`tests/e2e/tauriMock.ts`), so no real-Steam integration. The collection writer has its own test file (`src-tauri/src/steam/collections/tests.rs`, 459 lines).
- CI is strong for its size (`.github/workflows/ci.yml`): `cargo fmt --check` (:126), `clippy -D warnings` (:131, :192), `cargo test` (:136), Windows runner (:165), actionlint, typecheck, `oxlint --deny-warnings` (`package.json:27`), cargo-audit workflow, pinned action SHAs. No `clippy.toml` or `rustfmt.toml`, so default lints.
- Error handling: Tauri commands return `Result<T, String>`, so errors are untyped strings (`steam/api/mod.rs:13-16`). The collection writer is careful: refuses to write while Steam runs (`steam/collections.rs:526-531`), takes a shared write lock (`:511-519`), creates backups.
- `unwrap()/expect(` appears 292 times and `unsafe` 81 times (6 files: `steam/sam/windows_steam.rs`, `steam/detector.rs`, `app_data.rs`, `app_channel.rs`, `lib.rs`, `steam/sam/probe.rs`). Many unwraps are in test code (`collections/tests.rs` 36, `sam/tests.rs` 15); I did not separate the rest. The unsafe is Windows FFI, plausible for this app.

## Data loading vs SteamSift's speed requirement

Verdict here: **poor fit.**

- Library load is all-or-nothing. `reloadLibraryFromStores` awaits `fetchLibrary(...)` together with collections, installed apps and three store hydrations in one `Promise.all` (`App.tsx:705-719`), then merges and calls `setGames` once (`:773`). While `reloading && gameCount === 0` the app renders `<LoadingScreen />` (`App.tsx:1236-1237`).
- A cached owned-games list exists (`src/lib/ownedGamesCache.ts`, saved at `App.tsx:722-724`) but is used only after a failure, via a "Continue offline" button (`App.tsx:1134-1139`, `:1149-1175`). It does not give an instant first paint.
- Metadata is per-field in the network layer, which is the useful part: separate commands per source (`steam/api/mod.rs:30-80`: details, review summary, achievements summary, price overviews, release dates) and separate background loops for HLTB and achievements with concurrency settings (`stores/backgroundFetchStore.ts:29-34`, `:793-870`). Reviews come from a dedicated endpoint, achievements from another.
- But it is a background bulk pre-fetch ("Prepare cache", `docs/cache-and-network.md:21-31`), not on-demand per visible card. Nothing is scoped to "the game currently under review".
- Caching is whole-blob JSON. `details_cache.json` is serialized and rewritten in full on each change, debounced 300 ms (`stores/gameStore.ts:28-31`). Rust sees only an opaque string (`runtime_cache.rs:128-229`: `load_details_cache`, `save_details_cache`, one pair per cache). TTL is 30 days with a schema version (`lib/detailsCache.ts:3-4`, `:19-31`). There is no per-game or per-field record, no SQLite.
- Result: to get "name instantly, then reviews, achievements and images independently", you would replace the library load, the cache layer and the fetch orchestration, which is the core of the app.

## Removing extras

Mostly removable at the leaf level, expensive at the seams.

- Session Planner: `lib/sessionPlanner.ts`, `stores/sessionPlannerStore.ts`, `components/recommend/SessionPlanner.tsx` (1336 lines). Referenced from `Header.tsx` and from `stores/profileRuntime.ts:17,25,76,115`, which captures and restores every store into profile snapshots. Deleting means editing the profile format.
- Storage Planner and Pack My Deck: `lib/storagePlanner.ts`, `deckPack.ts`, matching stores and components. Referenced from `App.tsx`, `Header.tsx`, `CommandPalette.tsx`, `MetadataHealthCenter.tsx`, `lib/toolbarTools.ts`.
- CLI and MCP: separate bins, so deleting them is easy (`Cargo.toml:14-21`). But `pub mod mcp` and `pub mod api` are in `lib.rs:1,11`, and `automation` settings keys are threaded through `lib.rs:331-446`.
- Cleanup surface is about 15 files plus the profile and settings schemas, plus 8 matching e2e specs and the i18n tables. Feasible, but you spend the same weeks reading code you will then throw away.

## Fitting the review queue

- There is a close cousin: the Library Changes Inbox (`lib/libraryInbox.ts:1-50`, `stores/libraryInboxStore.ts`). It has event statuses `unread | reviewed | ignored | accepted | snoozed` and an `autocat-proposal` kind. It is per-event, not per-game-per-collection, and it is observed in bulk after the library loads (`App.tsx:780-798`).
- AutoCat proposals are computed and previewed as a diff, then applied in bulk (`lib/autoCategorizeDiff.ts`, `autoCategorizeApply.ts`, `components/categories/auto-categorize/AutoCategorizeDialog.tsx`, 1683 lines). There is no persisted per-game decision that beats rules later.
- So the queue would be new code in either path: a decisions table keyed by (appid, collection) with a "rejected never returns" rule, applied before AutoCat output. The cleanest place to hook is between rule evaluation and `applyImportedCollections` (`stores/categoryStore.ts`).
- Core mutual exclusivity (AAA/Known/Junk), "Completed overrides all" and the New-after-snapshot logic do not exist in the code and must be written either way.

## Project health

- Authors: 37 human commits by one person (Crimsab), 13 dependabot, 50 total, 2026-08-28 to 2026-12-04. Bus factor 1.
- History is shallow for a v0.8.10 product with 100k lines: it starts at v0.8.3, so earlier history was likely squashed or imported.
- Commit shape: large "feat:" PRs bundling many features (e.g. `2745f88`: ProtonDB, co-op matcher, smart sync, artwork override, Italian i18n in one). Cadence is bursty (11 commits Aug, 25 Sep, 9 Nov, 5 Dec).
- AI use: no AI co-author trailers found (only 4 self co-author lines). The volume per commit and uniform style suggest heavy AI assistance, but that is inference only.
- Upside: active, releases signed, security policy, docs site, localization.

## License

- GPLv3 (`LICENSE:1`). For a private personal fork you never distribute, there is no obligation to publish anything. Obligations start when you convey the binary or source to others: then you must offer the complete corresponding source under GPLv3.
- Copying even small modules into SteamSift makes SteamSift a derivative work. If you ever share it, it must be GPLv3 too. If you want the option to share or relicense, re-implement from the file formats and API behavior (facts, not code) rather than copy.
- I did not audit dependency licenses.

## Modules worth borrowing even if not forking

Read them as reference; copy only if you accept GPLv3 for SteamSift.

1. `src-tauri/src/steam/collections.rs` plus `collections/leveldb.rs`: parse and write `cloud-storage-namespace-1.json`, LevelDB catalog, diff-based save, backups, Steam-running guard. Highest value, hardest to reproduce. Its tests (`collections/tests.rs`) are a spec for the format.
2. `src-tauri/src/steam/api/family.rs` (509 lines): `IFamilyGroupsService` calls, shared apps, playtime. Directly serves the New collection.
3. `src-tauri/src/steam/local_library.rs` and `detector.rs`: local license and installed-library reads, Steam path detection.
4. `src-tauri/src/steam/api/details.rs` review and store parsing, as a reference for the endpoints used (`GetAppReviews` needs no key, per `docs/cache-and-network.md:9`).
5. `src-tauri/src/http_policy.rs`: rate-limit and proxy policy, if you want to avoid being blocked.
