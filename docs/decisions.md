# SteamSift decision log

Project decisions, newest first. Read this first in every new conversation and after every context compaction. Add an entry whenever something is decided; don't rewrite old entries, supersede them.

## Where things stand (updated 2026-12-07)

- **Phase:** pre-production. `docs/vision.md` v0.3 approved, no open vision questions. ADR 0001 (Tauri 2) accepted.
- **Research:** feasibility and competitors done, `docs/research/2026-12-07-feasibility-and-competitors.md`.
- **Spikes:** local Steam data done (`docs/spikes/2026-12-07-local-steam-data.md`). Write path and family library researched (`docs/research/2026-12-07-spike-write-path-and-family.md`).
- **Found:** Repressurizer, a closely matching competitor (see the research file). The user decides whether to try it before building.
- **Next:** that decision. If building: the real-file write test (backup first, the user's go-ahead), which settles `.modified.json` and `version`.

## 2026-12-07: New collection rules; stack is Tauri 2
Decided by the user:
- **New is exclusive.** A new game sits only in New. The one exception: a game that is already completed goes straight to Completed. Precedence: Completed > New > the other collections.
- **The user takes games out of New.** When the app opens, it proposes a target collection for each new game ("looks like AAA"). The user approves the proposal or moves the game somewhere else.
- **Stack: Tauri 2, Rust backend, React + TypeScript frontend** (ADR 0001 accepted). Libraries are chosen in the first feature spec.

## 2026-12-07: Vision approved, open questions answered
Decided by the user:
- **Vision v0.1 approved.** v0.2 adds the answers below.
- **Junk is a normal collection,** not Steam's Hidden list, so it can still be found by name.
- **New is in the MVP:** games that enter the family library after the saved snapshot.
- **No blocking for Completed:** a game with no achievements can be added by hand; SteamSift does not prevent it.
- **Collection names in Steam are Turkish:** `%100'ledim`, `%100'lenecek`, `AAA`, `Bilindik`, `Çöp`, `Yeni`.
- **Priorities:** speed first (no waiting for images or data), polished UI/UX second. The stack is chosen in ADR 0001.

## 2026-12-07: Project start
Decided by the user:
- **Name:** SteamSift. Valve's guidelines discourage names that start with "Steam"; accepted as a low risk for a personal tool, revisit if it is ever published.
- **Fresh start.** Nothing is ported from `RaijuMounun/SteamCollectionHelper` (Tauri, wrote to LevelDB, shelved).
- **Private for now.** Open-sourcing is decided after the MVP is in daily use.
- **Review over automation.** Rules only propose; the user approves or rejects in a UI, and decisions persist over rules. A CLI alone is not enough.
- **Core collections:** Completed (100%), To 100%, AAA, Known, Junk.
  - Completed overrides everything: a completed game appears nowhere else.
  - AAA, Known and Junk are mutually exclusive.
  - To 100% has no exclusivity rule.
- **Classification thresholds are not fixed yet.** Claude proposes; they are calibrated on the real library.
- **View modes** (by genre, review score, Metacritic) are wanted as in-app views, not as Steam collections. Not MVP.
- **SLM is not tried as a user**, because it has no review flow. Its source is read for how it writes collections.
