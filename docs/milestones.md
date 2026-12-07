# SteamSift milestones (approved 2026-12-07)

Status: approved by the user, 2026-12-07.

Each milestone ends in something the user can see or use. Each feature inside a milestone gets an approved spec in `docs/specs/` before code. Milestones are ordered by risk: the riskiest unknowns are settled first.

## M0: Skeleton

- A Tauri 2 project: Rust backend, React + TypeScript frontend.
- CI: Rust build, clippy, tests; frontend type check, lint, tests.
- Fixtures: sanitized copies of the real Steam files (the collection JSON and the namespace files), so all development and tests run on copies.

**Done when:** the empty app starts on Windows and CI is green.

## M1: Read everything

- Find Steam and the account.
- Read the collection JSON, including the existing collections.
- Read the family library through the family API. This needs the token flow: the user pastes or refreshes the token, and it expires.
- Fetch store data (reviews, publisher, price) and achievements.
- Cache everything locally (SQLite), per game and per field.

**Done when:** a debug view lists every family game, and each field fills in as it arrives.

## M2: Library view with progressive loading

- A virtualized game list. Names show instantly from the cache.
- Review count and summary, achievement progress and images each load on their own, with no full-page loading screen.
- SteamSift's own image cache, filled from Steam's `librarycache` first and the CDN second.
- Search.

**Done when:** the user opens the app and sees the whole library at once. Measure the time to first paint; the target is set in the spec.

## M3: Rules and the review queue

- Calibration view: the distribution of review counts, scores and publishers in the user's library, used to pick thresholds.
- Rules for Completed, AAA, Known and Junk. To 100% candidates.
- Review queue: approve, reject, or move a game. Bulk actions and keyboard shortcuts. Decisions persist and beat the rules.
- Precedence and exclusivity: Completed > New > AAA / Known / Junk. To 100% is free.
- Existing collections are imported as decisions. The existing `%100'ledim` and `%100lenecek` collections map to Completed and To 100%.

**Done when:** the whole library can be triaged in SteamSift. Nothing is written to Steam yet.

## M4: Write to Steam

- A preview of the changes (diff) before anything is written.
- A backup before every write, and restore from a backup.
- Write only while Steam is closed. Handle the `.modified.json` question.
- The real-file test (approved in advance): one change, then check it survives a restart and reaches the cloud.

**Done when:** the triaged result appears in the Steam client and survives a restart and a cloud sync.

**This is the MVP**, together with M5.

## M5: The New collection

- Snapshot the family library.
- New family games go to New, or straight to Completed if they are already completed.
- On launch, SteamSift proposes a target collection for each game in New, and the user triages it.

**Done when:** a game a family member buys shows up in New and can be triaged in a few seconds.

## Later

- View modes inside the app: by genre, review score, Metacritic.
- Launching games from SteamSift.
- Refreshing the token automatically, if a safe way exists.
