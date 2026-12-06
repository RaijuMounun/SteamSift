# Spike: local Steam data (2026-12-07)

Everything here was inspected read-only on the user's machine while Steam was running. No file was changed. Steam is at `C:\Program Files (x86)\Steam` (registry `HKCU\Software\Valve\Steam\SteamPath`).

## Spike 3: local image cache

`appcache/librarycache/<appid>/` holds 1258 app folders, 339 MB in total. The folders cover the family library too, not only owned games.

| What | Count |
|---|---|
| Folders with a portrait capsule (`library_600x900.jpg`) | 489 (457 at the top level, the rest in a hash-named subfolder) |
| Folders with `header.jpg` | 988 |
| Folders with neither | 158 |

Other files in a folder: `library_hero.jpg`, `library_hero_blur.jpg`, `logo.png`, and a hash-named `.jpg` (the icon).

**Conclusions:**
- Steam downloads artwork lazily: only games shown in its library at some point have a portrait capsule. The local cache alone covers fewer than half of the portrait covers.
- SteamSift needs its **own image cache**. On first sync it fills the cache in the background, copying from `librarycache` when the file exists and downloading from the CDN when it doesn't. After that, every image is local.
- Until the portrait capsule arrives, the UI shows `header.jpg` or a placeholder, so nothing ever waits.
- Look up subfolders as well: some capsules sit in `<appid>/<hash>/library_600x900.jpg`.

## Spike 2 (local part): the collection file

Directory: `userdata/<accountid>/config/cloudstorage/`

| File | Content |
|---|---|
| `cloud-storage-namespace-1.json` | 267 entries; collections plus other keys (showcases, `NewContentRollup_<appid>`, …) |
| `cloud-storage-namespace-1.modified.json` | `[]`, empty while Steam runs with nothing pending |
| `cloud-storage-namespaces.json` | `[[3,"0"],[1,"1198"],[4,"0"]]`: per namespace, the latest version number |
| namespaces 3 and 4 | empty |

**Format:** a JSON array of `[key, entry]` pairs. A collection entry looks like this:

```json
["user-collections.uc-TDeFdNLI8bAQ", {
  "key": "user-collections.uc-TDeFdNLI8bAQ",
  "timestamp": 1789662124,
  "value": "{\"id\":\"uc-TDeFdNLI8bAQ\",\"name\":\"%100'ledim\",\"added\":[<appids>],\"removed\":[]}",
  "version": "1102",
  "conflictResolutionMethod": "custom",
  "strMethodId": "union-collections"
}]
```

- `value` is a **JSON string** inside JSON.
- `timestamp` is Unix seconds.
- `version` is a string that looks like the namespace-wide counter (the highest one is `1197`, and `namespaces.json` says `1198`).
- A deleted collection keeps its key, with `"is_deleted": true` and no `value`.
- `union-collections` conflict resolution means Steam **merges the `added` lists** when the local and cloud copies disagree. Removing a game from a collection may need care, because a merge can bring it back. Verify this.
- Built-in collections are `user-collections.favorite` and `user-collections.hidden`.
- A **dynamic collection** carries a `filterSpec` (`nFormatVersion: 2`, `filterGroups[]` of `{rgOptions, bAcceptUnion}`).

**Existing collections on the account (important for the MVP):**
- `%100'ledim`: 17 games
- `%100lenecek`: 53 games
- `skimde değil`: 179 games
- Favorites: 125 games
- one dynamic collection
- several deleted ones

The user has already sorted part of the library by hand. SteamSift must **import the existing collections as user decisions** on first run, so it never overrides or duplicates that work. Map the existing `%100'ledim` and `%100lenecek` to Completed and To 100% instead of creating new ones.

## Still open

- **Write procedure:** what goes into `.modified.json`, which `version` and `timestamp` to set, and whether Steam must be closed. A research agent is reading SLM's source for this.
- **Safe test:** after a backup, make one change to a test collection with Steam closed. Then check that it survives a Steam restart and appears on another device or in the web library. This needs the user's go-ahead, because it touches the real file.
- **Family library:** which local file or API lists the family-shared apps. Cross-check against the 1258 `librarycache` folders.
