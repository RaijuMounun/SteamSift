# Feasibility and competitors (2026-12-07)

One web-research agent (Sonnet), checked against GitHub. Confidence: medium. There is no Valve technical documentation, so the storage details come from tool source code and issues.

## Verdict

Writing Steam collections from an outside tool is possible today, but it depends on an undocumented file format. The claim "Steam closed library access and hid the APIs" is mostly false. Valve never documented collection storage and has no public write API, and the storage has moved twice. Each move broke existing tools.

The earlier attempt (`RaijuMounun/SteamCollectionHelper`, Tauri) wrote to LevelDB. LevelDB is the client's Chromium localStorage cache, which Steam regenerates. That is the likely reason it failed.

## How collections are stored and synced

- **Current store:** `userdata/<accountid>/config/cloudstorage/cloud-storage-namespace-1.json`. Steam Library Manager reads and writes it, and changes show up after a Steam restart. Source: [SLM](https://github.com/Switch-Bros/SteamLibraryManager).
- **Upload queue:** `cloud-storage-namespace-1.modified.json`. If a tool writes only the main JSON, the change is never uploaded, and the old cloud state comes back on another PC or after a re-login. The `version` field is assigned by the server, so a client must not set it. Source: [Depressurizer issue #72](https://github.com/julianxhokaxhiu/Depressurizer/issues/72) (2026-04, one reporter, still open).
- **Old layer:** LevelDB under `htmlcache`, with keys like `user-collections.uc-XXXX` and values `{id, name, added, removed}`. Steam locks it while running and can overwrite it. Source: [DumpSteamCollections](https://github.com/sonic2kk/DumpSteamCollections) (2024, possibly stale).
- **Older still:** `sharedconfig.vdf` categories, described by users as obsolete.
- **Non-Steam shortcuts** are stored separately, in `shortcuts.vdf` and `localconfig.vdf`.
- **Valve's own statement:** collections sync through Steam Cloud. The format is not documented. Source: [Steam Support](https://help.steampowered.com/faqs/view/68D2-35AB-09A9-7678).

## Write approaches, most robust first

1. **Edit the JSON file directly**, with Steam closed and backups, updating the main file and `.modified.json` together. SLM and Depressurizer 9.x use this.
2. **Client mod** (Millennium or Decky) that calls Steam's in-client collection API. Steam then does the writing and the cloud sync. The user must install a mod, and it can break on client updates.
3. **LevelDB edit.** This is a stale cache layer and is not recommended.
4. **Steam Web API.** It can read owned games, playtime and achievements, but it has no collection write endpoint.

## Competitors

| Tool | Approach | Last activity | Notes |
|---|---|---|---|
| [Repressurizer](https://github.com/Crimsab/Repressurizer) | JSON edit, Steam must be closed; Tauri 2 (Rust + React), GPLv3 | 2026-12-04, versioned releases, 31 stars | **Closest competitor, found on 2026-12-07 by the write-path spike.** Its feature list: AutoCat rules (genres, tags, publishers, playtime…), cached reviews, achievements, HLTB, **Steam Family entries**, preview before writes, backups and restore, "Library Changes Inbox", "Collection Time Machine". It also skips `.modified.json`. Whether it has a per-game approve/reject queue whose decisions persist is not checked yet. |
| [Steam Library Manager](https://github.com/Switch-Bros/SteamLibraryManager) | JSON edit | 2026-06 (v1.5.1) | 17 auto-categorize rules, AND/OR/NOT smart collections, HLTB, ProtonDB, achievements. Issue #14 (2026-10): genre auto-categorize does nothing on a 796-game library. No review flow. Read its source for the write path. |
| [Depressurizer 9.x fork](https://github.com/julianxhokaxhiu/Depressurizer) | JSON, optional LevelDB | 2026-06, archived | No cloud upload (#72); categories not fetched (#67). |
| [Depressurizer (original)](https://github.com/Depressurizer/Depressurizer) | `sharedconfig.vdf` | Archived | 1.5k stars. Not shown to work with the current format. |
| [Collections+](https://github.com/luthor112/steam-collections-plus) | Millennium plugin | 2026-11 | Bulk add and remove, folders. No rules. |
| [TabMaster](https://github.com/Tormak9970/TabMaster) | Decky plugin | 2026-11 | Library tabs on Steam Deck. |

## Gaps no tool fills

- Correct handling of `.modified.json`, so edits reach the cloud.
- A dry-run, diff or undo before writing.
- A human review step: approve or reject what a rule proposes.
- Tracking newly added family-library games.
- Proven reliability on large (~1000 game) libraries.

## Not verified

- Whether Steam must be closed for the JSON edit.
- Whether SLM handles the cloud upload correctly.
- Which in-client API the Millennium plugins call.
- Whether `GetOwnedGames` or a family API can list family-shared games (see the vision's risks).
