# ADR 0001: App stack

- Status: **accepted** (2026-12-07, by the user). Revised the same day: the frontend is Svelte 5, not React (see "Revision").
- Context: `docs/vision.md`, "Speed and UX"

## Context

The user's top requirement is speed: the library must show instantly, without waiting for images or data. The second is a polished UI/UX. The app runs on Windows 11. It reads and writes local Steam files, calls the Steam Web and Store APIs, and shows a review UI for about 1000 games with cover art.

Perceived speed depends mostly on the **data path**, not the UI framework. Every framework below can show 1000 cards smoothly. Each one is slow if it fetches images from the network on demand. So whatever the stack, the app must do three things:
- keep a local cache of game data, refreshed in the background;
- load cover images from Steam's local library cache (`appcache/librarycache`), with the CDN as a fallback;
- virtualize the game lists, so only visible cards render.

## Options

| | Tauri 2 (Rust + Svelte 5/TypeScript) | Flutter desktop (Dart) | Local web UI + Python |
|---|---|---|---|
| Speed | Native Rust backend; the WebView2 UI is fast with virtualized lists | Very fast rendering (own engine) | Python backend is fine, but packaging and startup are slower |
| UI/UX polish | Largest component and design ecosystem; the design tools Claude offers produce web UI | Good, but desktop widgets look less native; fewer ready components | Same web ecosystem, but it runs in a browser tab, not an app |
| Fit with the user | Same stack as WinRice: skills carry over both ways | The user knows Flutter from mobile | The user knows Python |
| File and system work | Rust: strong typing and tests for the risky collection write | Dart file I/O is fine | Fine |

## Proposal

**Tauri 2 with a Rust backend and a Svelte 5 + TypeScript frontend (SvelteKit with the static adapter).**

- **Rust** owns everything risky or heavy: the Steam file reader and writer, backups, the local cache (SQLite), and API calls.
- **The frontend** only renders. It gets data from Rust and loads images from local files through Tauri's asset protocol.

Main reasons:
- It is the same stack as WinRice, so the user learns one stack well instead of two half-way.
- The web ecosystem gives the most help for the UI/UX polish the user wants.

Flutter desktop is a solid second choice, if the user would rather build on what they already know.

## Consequences

- The specific libraries (UI kit, virtualization, state management, SQLite crate) are decided in the first feature spec, not here.
- WinRice's ADRs on code structure and testing can be reused as a starting point after review, not copied blindly.

## Revision (2026-12-07)

The first version proposed React and gave "same stack as WinRice" as the main reason. That was wrong: WinRice uses Svelte 5 (WinRice ADR 0002). The user chose **Svelte 5**, so the main reason holds again.

Svelte compiles to small output, which suits the speed requirement. Virtualized lists are available for it.

The controls from WinRice ADR 0002 apply here too:
- runes only, with no Svelte 4 syntax;
- `svelte-check --fail-on-warnings` and `eslint-plugin-svelte` run in CI;
- the official Svelte docs are given to the coding agent when frontend work starts;
- locale-aware case handling and sorting for Turkish.
