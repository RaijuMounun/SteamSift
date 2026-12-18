# SteamSift decision log

Project decisions, newest first. Read this first in every new conversation and after every context compaction. Add an entry whenever something is decided; don't rewrite old entries, supersede them.

## Where things stand (updated 2026-12-18)

- **Phase:** pre-production. `docs/vision.md` v0.3 approved, no open vision questions. ADR 0001 (Tauri 2) accepted.
- **Research:** feasibility and competitors done, `docs/research/2026-12-07-feasibility-and-competitors.md`.
- **Spikes:** local Steam data done (`docs/spikes/2026-12-07-local-steam-data.md`). Write path and family library researched (`docs/research/2026-12-07-spike-write-path-and-family.md`).
- **Found:** Repressurizer, a closely matching competitor. Assessed for forking: `docs/assessment/2026-12-07-repressurizer-fork.md`. Recommendation: build fresh and borrow or study its collection writer, family API and local-library modules (about 3-4k of 104k lines). Its load path awaits the whole library (`App.tsx:711-718`, checked by hand), which is the opposite of our progressive loading.
- **Milestones:** `docs/milestones.md` approved 2026-12-07 (M0 skeleton … M5 New; MVP = M4 + M5).
- **M0:** implemented 2026-12-09 (skeleton, fixtures, cloud-storage parser, CI). Done when CI is green on GitHub.
- **M0 done:** CI green on GitHub (2026-12-09).
- **M1:** spec 002 approved 2026-12-11 and implemented the same day: appinfo/text-VDF/local readers, network sources, per-field SQLite cache, loading pipeline, Credential Manager, debug table. Checks pass locally. Real-data try without credentials: local data for the whole library in about 0.3 s, a second launch shows everything from the cache in about 20 ms.
- **M1 blocker:** Steam stopped giving the family token to web pages (December 2026). Spec 002 revision 1 (in-app Steam login) approved 2026-12-18.
- **In-app login:** implemented 2026-12-18. A live login test is waiting for the user's phone (Steam Guard needs the mobile app).
- **M1 review:** one review pass found 17 issues (2 high, 7 medium, 8 low). All are fixed on branch `m1-quality`, in its pull request.
- **Next:** the user reviews the `m1-quality` pull request. After that, the live login test closes M1.

## 2026-12-18: Branches and pull requests; no more pushes to main (the user)
- Every change goes on its own branch. Claude opens a pull request, waits for green CI, runs the code review itself, fixes what it finds, and merges once CI is green and the review passes (the user, 2026-12-18, replacing "the user runs the review").
- The M1 commits up to `b7e1d1b` went to main before this decision. The first pull request (`m1-quality`) reviews all of M1 and fixes what the review finds.

## 2026-12-18: Family list through an in-app Steam login (spec 002 revision 1, approved by the user)
- **Why:** the token page (`pointssummary/ajaxgetasyncconfig`) no longer returns the token, and no store page source holds it. The two options were an in-app login window and asking the user to copy the `steamLoginSecure` cookie by hand. The user chose the login window: Steam's own page takes the password, the session renews itself, and the user never handles a session secret. The cookie paste would mean copying a full store session by hand, about once a day.
- **The Web API key stays** in Credential Manager. It is checked on save and before each achievements run.
- **Achievements API covers owned games only** (spec 002 §7.1). For family-shared games Steam answers 403 "Profile is not public" whatever the privacy settings. The loader asks `GetOwnedGames` first. M3 must plan for family-shared games that have no local achievement data.
- **Without a family list,** store data and achievements run on the games appinfo knows locally (564 for the user), so the app is still useful before login.

## 2026-12-11: M1 implementation choices (Claude, within spec 002)
- **The appinfo fixture lives at `tests/fixtures/steam/appcache/appinfo.vdf`**, mirroring Steam's layout, so the loader runs on the fixture folder as if it were a Steam install.
- **Dependencies are optimized in dev builds** (`[profile.dev.package."*"] opt-level = 2`). A debug load of the real library took 4.2 s, mostly unoptimized SQLite; with this it takes 0.3 s. Our own crates stay at opt-level 0 for fast compiles.
- **Without a game list** (no family token on the first run) the debug view shows every app that appinfo marks as a game, so the user sees their library at once.
- **"Asked, nothing found" is stored as `null`** (delisted store items, apps without achievements), so they are not re-asked before their TTL.
- **Non-game values** (the tag name list) go in a `meta` table in the same cache.
## 2026-12-09: M0 implementation choices (Claude, within spec 001)
- **SvelteKit 3, not 2.** Every SvelteKit 2 release is flagged by `npm audit` (one high advisory, about server features a static Tauri app doesn't use). Kit 3 is clean. Its changes, applied: the config lives in `vite.config.js` (no `svelte.config.js`), `tsconfig.json` extends `$app/tsconfig`, and the `$lib` alias is kept with `alias: { $lib: "src/lib" }`, because Kit 3's default `#lib` subpath import did not type-check without file extensions. WinRice is still on Kit 2; the same migration will apply there.
- **The fixture maker is a small Rust crate** (`tools/make-fixtures`) instead of a script, so it needs no Python. It refuses to write output that still contains the account ID.
- **Placeholder icon:** a drawn sieve; the real icon comes with UI design work.

## 2026-12-07: Spec 001 approved; public repo; MIT OR Apache-2.0; no copied code
Decided by the user:
- **Spec 001 (M0 skeleton) approved.**
- **The repo is public** on GitHub, `RaijuMounun/SteamSift`. Steam data in the repo stays sanitized: no account ID, fixtures trimmed. The Valve name guideline is accepted as a low risk (entry "Project start").
- **No code is copied from Repressurizer.** Claude reads its code to learn the approach, then writes SteamSift's own code from our specs; no line-by-line translation. This supersedes the "decided per module" part of "Build fresh, not a fork".
- **Licence: MIT OR Apache-2.0** (Claude's recommendation, accepted; the user has no plans to earn from it). Same as WinRice and the Rust ecosystem convention; it is possible because no GPL code is copied.

## 2026-12-07: Frontend is Svelte 5; milestones approved
- **Milestone plan approved** (user).
- **Svelte 5, not React** (user). ADR 0001 had said React matches WinRice; WinRice actually uses Svelte 5. ADR 0001 is revised, and WinRice ADR 0002's controls apply.

## 2026-12-07: Build fresh, not a fork
Decided by the user, following the assessment (`docs/assessment/2026-12-07-repressurizer-fork.md`):
- **SteamSift is built fresh.** Repressurizer's collection writer, family API client and local-library reader are references.
- **Copying versus rewriting** its GPLv3 code is decided per module, in the spec that needs it. Copied code makes SteamSift GPLv3 if it is ever distributed.

## 2026-12-07: Progressive loading; write test approved; fork question
Decided by the user:
- **Progressive, per-field loading** is a hard requirement (vision, "Speed and UX"). Every field appears as soon as it arrives. Nothing waits for images, and there is no full-page loading screen.
- **The real-file write test is approved in advance.** Run it when the write path is being built, with a backup first.
- **The user asks whether to fork Repressurizer** (GPLv3) instead of starting fresh: drop unneeded features and add our own. A code-quality and architecture assessment comes first.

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
