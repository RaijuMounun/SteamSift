# Spec 002: M1, read everything

- Status: **draft** (2026-12-11), waiting for the user's approval
- Milestone: M1 (`docs/milestones.md`)
- Based on:
  - `docs/research/2026-12-11-m1-data-sources.md` (formats, endpoints, load order);
  - `docs/research/2026-12-07-spike-write-path-and-family.md` (family API);
  - `docs/spikes/2026-12-07-local-steam-data.md`.

## Goal

SteamSift knows every game in the family library and everything M3 needs about each one. Each field is loaded on its own and shown the moment it arrives (vision, "Speed and UX"). M1 has no real UI yet: a plain debug table proves the data path. The real library view is M2.

## 1. Sources, in load order

Local sources are read on every launch and need no network. Network sources fill in what is missing, in priority order. A source failing never blocks another source.

| Tier | Source | Gives | Notes |
|---|---|---|---|
| 0 | SteamSift's own cache (SQLite, section 3) | Everything from the last run | Shown before anything else. |
| 0 | `cloud-storage-namespace-1.json` (M0 parser) | Existing collections | |
| 0 | `appcache/appinfo.vdf` (binary, v41) | Name, type, publishers, developers, review score bucket (1–9) and %, Metacritic, tag IDs, genre, release date | About 1600 apps on the user's machine, but not every family game. |
| 0 | `userdata/<id>/config/librarycache/<appid>.json` | Achievements unlocked and total | Only apps the user has opened in Steam (about 360). |
| 0 | `userdata/<id>/config/localconfig.vdf` (text VDF) | Playtime, last played | Few apps; the family API has more. |
| 1 | `IFamilyGroupsService/GetSharedLibraryApps` (access token) | **The game list**: appid, name, owners, `rt_time_acquired`, playtime, app type | The source of truth for "which games exist". |
| 1 | `IStoreService/GetTagList` (no key), once a week | Tag ID → name | |
| 2 | `IStoreBrowseService/GetItems` (no key), batches of 100 | **Review count**, review label, publishers, price, tags | Fills what appinfo lacks. Checked by hand: it returns `review_count` and `review_score_label`. |
| 3 | Achievements Web API (API key) | Unlocked and total for apps that have no `librarycache` file | Try `GetAchievementsProgress` (batched) first, then per-app `GetPlayerAchievements`. Whether family-shared games work is verified in this milestone (section 7). |
| — | HowLongToBeat | — | **Not in M1.** It is fragile (its auth changed three times in 2026) and only To 100% suggestions need it. Decided in M3. |

**Priority inside a tier:** in M1, games are fetched in list order. From M2 on, the games on screen go first.

## 2. Accounts and credentials

- **Steam folder:** read from the registry (`HKCU\Software\Valve\Steam\SteamPath`). It can be changed in settings.
- **Account:** the most recently logged-in user from `config/loginusers.vdf`. If there are several, the user picks one.
- **Web API key** (only for tier-3 achievements): the user creates it at steamcommunity.com/dev/apikey and pastes it once.
- **Family access token:** the user opens the token page in their browser while logged in, copies the JSON and pastes it into SteamSift.
  - SteamSift reads `webapi_token` from the pasted JSON and shows when the token expires.
  - When it expires, the family list is served from the cache, and the user sees a small "token expired: refresh" notice. Nothing else stops working.
  - SteamSift never asks for a password and never reads or stores browser cookies.
- **Storage:** the key and the token are kept in Windows Credential Manager (the `keyring` crate), not in the SQLite file or in plain files.

## 3. Cache and data model

- **SQLite** (`rusqlite` with the bundled SQLite), in the app's data folder, so it is never in Steam's folder or the repo.
- **One row per game and field:** `game_field(appid, field, value_json, source, fetched_at)`, with `(appid, field)` as the key.
  - Each field updates on its own, which is what progressive loading needs.
  - Adding a field later needs no schema migration.
- A `game(appid, first_seen, last_seen)` table keeps the set of known games. M5's New collection diffs against it.
- **Freshness, stale-while-revalidate:** the cached value is shown at once, and the source is asked again in the background when the value is older than its time to live:
  - family list: every launch;
  - GetItems: 7 days;
  - achievements: 1 day for games played since the last fetch, 30 days for the rest;
  - tag names: 7 days.
- **Source precedence when two sources give the same field:** the newer network value wins over appinfo. appinfo wins over nothing.

## 4. Loading pipeline and events

- Rust runs the sources as independent async tasks (tokio). Each task writes its fields to SQLite and sends `FieldUpdate { appid, field, value }` events to the UI over a Tauri channel.
- Events are batched, at most one batch every 50 ms, so 1000 games don't mean 1000 separate UI updates.
- The UI keeps one map keyed by appid. Each field renders on its own; a missing field shows a small placeholder in its own cell only.
- **Network politeness:**
  - at most 2–4 requests in flight per host;
  - exponential backoff on 429 or 5xx;
  - a source that keeps failing is paused and its error is shown in the debug view, without blocking other sources.
- `steamsift-core` owns all of this. `src-tauri` only forwards commands and events (spec 001).

## 5. Parsers and libraries

| Need | Choice | Licence |
|---|---|---|
| appinfo.vdf v41 (binary) | **Our own parser** in `steamsift-core::steam::appinfo`. The format is small and documented in the research file. | ours |
| Text VDF (`loginusers.vdf`, `localconfig.vdf`) | Our own small parser. The format is simple, and it avoids a dependency for two files. | ours |
| HTTP | `reqwest` with rustls | MIT/Apache-2.0 |
| Async | `tokio` | MIT |
| SQLite | `rusqlite` (bundled) | MIT |
| Credentials | `keyring` | MIT/Apache-2.0 |
| Registry | `winreg` | MIT |

Every licence is checked again when the dependency is added.

## 6. Testing

- **No network in tests.** Every HTTP source sits behind a trait. Tests use a fake that serves recorded responses from `tests/fixtures/http/`:
  - the store and tag responses are public data;
  - the family and achievement responses are sanitized: fake account ID, fake owners.
- **appinfo fixture:**
  - `make-fixtures` gets a mode that writes a small `appinfo.vdf` holding a few well-known public apps, so it is not the user's library;
  - add a test for the header check: an unknown version is a clear error, not garbage.
- **Text VDF parser:** fixtures cover quoting, escapes, nesting and Turkish characters.
- **Pipeline tests,** with fake sources and a fake clock:
  - a slow source never delays a fast one;
  - a failing source does not stop the others;
  - stale values are shown and then refreshed;
  - batching of UI events.
- **Cache:** values round-trip, and the game set is diffed correctly.

## 7. Verify during M1 (unknowns from the research)

1. Whether the achievements API answers for **family-shared** games with the user's API key. If it doesn't, Completed and To 100% cover only the games that have local `librarycache` data, and M3 is told.
2. What the family token page returns, and how long the token lasts.
3. Whether `GetItems` keeps working without a key at about 10 batches per launch.

## 8. Done when

1. On first run SteamSift finds Steam and the account. The user pastes the API key and the family token once.
2. The debug view lists **every family game**: compare the count with Steam's own family library page.
3. **Every field arrives on its own:**
   - names from local data or the cache appear before any network call returns;
   - review count, achievements and other fields fill in cell by cell;
   - there is no full-page loading state.
4. **The second launch** shows the whole table from the cache immediately and refreshes in the background.
5. **Turning the network off** still shows everything cached, with a visible offline notice.
6. The three unknowns in section 7 are answered in `docs/decisions.md`.
7. CI is green, with the tests in section 6.

## Out of scope

- The real library UI, images and search (M2).
- Rules and the review queue (M3).
- Any write to Steam's files (M4).
- HLTB (decided in M3).
