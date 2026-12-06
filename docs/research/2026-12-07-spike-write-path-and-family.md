# Spike: Steam collections write path and Steam Family library

Date: 2026-12-07. Research only; no Steam files touched.
SLM = Steam Library Manager, commit `446a136e` (2026-06-13, master). Links use `blob/446a136e/...`.

## A. Write path

**Bottom line.** SLM does NOT touch `.modified.json` (no occurrence in non-test code) and does NOT write `is_deleted`. It requires Steam closed (hard). The Depressurizer issue #72 (Apr 2026) explains why skipping `.modified.json` loses changes in the cloud. Repressurizer (Tauri/Rust+React, GPL-3, same stack as SteamSift) also skips `.modified.json`.

### SLM procedure (`steam_library_manager/core/cloud_storage_parser.py`)
1. Path: `<steam>/userdata/<accountid>/config/cloudstorage/cloud-storage-namespace-1.json` (L56-63).
2. `load()` reads the whole file as a JSON list of `[key, {key,timestamp,value,version,...}]` pairs. `value` is a JSON string. Only `user-collections.*` keys are parsed (L70-105).
3. `save()` does a delta merge (L120+). Non-managed `user-collections.*` entries and all other keys are preserved. Managed keys are dropped and rewritten (L135-150).
4. Special collections: names are mapped to ids `favorite` / `hidden` (L41-54). Empty ones are skipped (L179-182). Custom ids not starting with `uc-` or `from-tag-` become `from-tag-<name>` (L190-197).
5. Entry written (L205-213):
   `[key, {"key": key, "timestamp": int(time.time()), "value": json.dumps({"id","name","added","removed"[, "filterSpec"]}), "version": str(int(time.time() % 10000))}]`
6. Safety net: warns if the new file is below 90% of the old size (L218-232). Backup via `BackupManager.create_backup` (`core/backup_manager.py`): `shutil.copy2` to `<stem>_<unixts>.json` in the same folder, rotated to `MAX_BACKUPS = 5` (`config.py` L76). Then a plain `open(...,"w")` (non-atomic) at L236-239. Stores mtime for external-change detection (`has_external_changes`, L107-111).
7. Deletions: keys are only removed from the list (`_deleted_keys`). No tombstone `is_deleted:true` entry. This probably will not propagate deletions to the cloud (inference, untested).

### Steam running
- Startup: `main.py` L234 shows a dialog and `sys.exit(0)` if Steam runs.
- Save: `ui/actions/file_actions.py` L37-44 shows `SteamRunningDialog`; save only proceeds on `CLOSE_AND_SAVE`.
- Detection: `core/steam_account_scanner.py` L98-112, via psutil process names `steam(.exe)` / `steamwebhelper(.exe)`. A `kill_steam_process` helper exists.
- Repressurizer is stricter: `collections.rs` `save_collections_unlocked` returns an Err if `sam::is_steam_running()`. It uses atomic validated writes and a rollback helper, `persist_catalog_pair_with`. Backups are a catalog copy plus a JSON description of the diff.

### Entry JSON example (SLM output, formatted)
```json
["user-collections.uc-abc123", {
  "key": "user-collections.uc-abc123",
  "timestamp": 1765100000,
  "value": "{\"id\":\"uc-abc123\",\"name\":\"Co-op\",\"added\":[620,730],\"removed\":[]}",
  "version": "4321"
}]
```
Special ids: `user-collections.favorite`, `user-collections.hidden` (same value shape, `id` = `favorite`/`hidden`). Dynamic collections carry a `filterSpec` in `value`; both tools preserve those entries untouched.

### Pitfalls
- **Cloud upload queue (main risk).** Depressurizer #72 (reporter's own tests, with a C# patch) says: Steam appends changed keys to `cloud-storage-namespace-1.modified.json` and uploads only those. Edits written only to the main JSON show locally but are never uploaded. Another PC or re-login then restores the old cloud state. The reporter says Steam adds keys to `.modified.json` on a manual edit, then clears it and assigns server `version`s once online. Proposed fix: after writing the main JSON, add every touched `user-collections.*` key to `.modified.json` (a JSON array of key strings; merge with the existing content, write compact). This is single-reporter evidence, not Valve documentation. SteamSift should verify it empirically in a spike with a throwaway Steam account or a backup.
- **`version`.** The reporter says Steam's native entries use a server-assigned integer string (e.g. `"3697"`) and clients should not invent it. SLM writes `time % 10000`, which is arbitrary. Repressurizer writes a date string plus `conflictResolutionMethod: "custom"` and `strMethodId: "union-collections"` (`collections.rs` L219-226), which native entries lack per #72. Unknown whether Steam tolerates arbitrary versions; the safest option is to preserve the existing `version` for existing keys and test omitting it for new ones (unverified).
- Re-check for external changes immediately before writing (SLM only warns and still overwrites).
- Hidden: SLM `get_hidden_apps`/`set_app_hidden` are stubs, with a comment saying hidden state lives in `localconfig.vdf`. Its cloud JSON path still writes a `hidden` collection if present. The current location of hidden state is unverified.
- SLM's open issues (5 total, #10-#14) contain no report of lost or reverted collections. Closed #12 is a stale `steam.pipe` startup bug on Linux. The lost-changes evidence is Depressurizer #72 only.

### Sources
- SLM: [cloud_storage_parser.py](https://github.com/Switch-Bros/SteamLibraryManager/blob/446a136e/steam_library_manager/core/cloud_storage_parser.py), [backup_manager.py](https://github.com/Switch-Bros/SteamLibraryManager/blob/446a136e/steam_library_manager/core/backup_manager.py), [file_actions.py](https://github.com/Switch-Bros/SteamLibraryManager/blob/446a136e/steam_library_manager/ui/actions/file_actions.py), [main.py](https://github.com/Switch-Bros/SteamLibraryManager/blob/446a136e/steam_library_manager/main.py)
- [Depressurizer issue #72](https://github.com/julianxhokaxhiu/Depressurizer/issues/72)
- [Repressurizer collections.rs](https://github.com/Crimsab/Repressurizer/blob/HEAD/src-tauri/src/steam/collections.rs) (HEAD as of 2026-12-04)

## B. Family library

**Bottom line.** A working method exists: `IFamilyGroupsService/GetSharedLibraryApps/v1`, called with a user `access_token` (not a Web API key). It returns `rt_time_acquired` per app, so detecting newly added games is feasible.

### Methods, ranked
1. **Web API with Store `webapi_token` (works; used by two open-source projects).**
   - Get the token: while logged in to the store, `GET https://store.steampowered.com/pointssummary/ajaxgetasyncconfig` returns `data.webapi_token`. SteamFamilyNotifier fetches it with the `steamLoginSecure` cookie. Repressurizer instead has the user paste the JSON via an explicit clipboard import (issue #46, closed by #48). The token expires, and the notifier README says it rotates daily.
   - `GET https://api.steampowered.com/IFamilyGroupsService/GetFamilyGroupForUser/v1/?access_token=T` returns `response.family_groupid` (and `is_not_member_of_any_group`).
   - `GET .../IFamilyGroupsService/GetSharedLibraryApps/v1/?access_token=T&family_groupid=G&include_own=true` (Repressurizer also sends `include_excluded=true`, `include_free=true`, `include_non_games`, `language`, `steamid`).
   - Code: [SteamFamilyNotifier run.py](https://github.com/AriannaStory/SteamFamilyNotifier/blob/main/run.py) (`fetch_webapi_token`, `fetch_family_id`, `fetch_steam_library`) and Repressurizer `steam/api/family.rs` (`fetch_family_groupid`, `fetch_shared_family_apps`).
2. **Web API key.** The xpaw reference lists a `key` param, but the notifier README says a regular key will not work, and Repressurizer says one "may be rejected". Not recommended.
3. **Local disk.** Not found. Repressurizer reads own licenses from `licensecache` (`local_library.rs`), which I did not confirm contains family licenses. Treat as unavailable.

### Response fields (from the [Valve protobuf dump](https://github.com/SteamTracking/Protobufs/blob/master/webui/service_familygroups.proto))
`response.owner_steamid`, `response.apps[]` with: `appid`, `owner_steamids[]`, `name`, `sort_as`, `capsule_filename`, `img_icon_hash`, `exclude_reason` (int enum, 0 = shared normally), `rt_time_acquired` (uint32 unix), `rt_last_played`, `rt_playtime`, `app_type` (1 = game; others non-game), `content_descriptors[]`. The notifier code reads `owner_steamids`, `name`, `appid` and `rt_time_acquired`, so those fields appear live in 2025-26 responses.

### Newly added games
`rt_time_acquired` is used by the notifier to find "added in last N days" (`run.py` L132-135). Safer for SteamSift: persist the set of appids seen last run and diff. The timestamp is the acquire time (for a family-shared app, whose acquire time is unclear; unverified).

### Notes for SteamSift
- The token is session-scoped and user-supplied; store minimal data, never persist cookies (Repressurizer's approach).
- `include_own=true` returns the user's own games too; filter with `owner_steamids`.

## Unverified
- Whether `.modified.json` is a JSON array of key strings (the issue's code implies so) and whether Steam accepts our writes without server-style `version`. Needs an experiment.
- Whether Steam must be closed when only `.modified.json` is touched.
- Current location and format of the `hidden` state in 2026 clients.
- Exact meaning of `exclude_reason` values and whose time `rt_time_acquired` is for shared apps.
- Token lifetime (the notifier says daily; not in Valve docs). `GetSharedLibraryApps` is undocumented by Valve; the only parameter reference is [xpaw](https://steamapi.xpaw.me/IFamilyGroupsService), which says its own author does not know the semantics.
- Any on-disk family list in the Steam client.
