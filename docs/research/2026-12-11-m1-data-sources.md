# M1 data sources (research, 2026-12-11)

Verified on this machine (read-only, aggregates only) and against live public endpoints on 2026-12-11. Third-party claims are marked.

## 1. appinfo.vdf

**Correction: the file is v41, not v29.** Bytes `29 44 56 07` are the little-endian u32 `0x07564429`. The low byte `0x29` is 41 decimal. Known magics: v40 = `0x07564428` (Dec 2022) and v41 = `0x07564429` (Jun 2024). Newer v42 shards the data into 256 files, `appinfo_XX.vdf`. Our file is still a single-file v41. Steam may move to v42 later, so detect the magic and fail clearly on an unknown one. ([SteamDatabase/SteamAppInfo](https://github.com/SteamDatabase/SteamAppInfo), MIT, tier 1/2.)

**Layout (little-endian).** I confirmed this with a throwaway parser that read all 1631 apps with no errors.
- Header, 16 bytes: `u32 magic`, `u32 universe` (always 1), `i64 string_table_offset`.
- App records start at byte 16 and repeat until `appid == 0`.
  - `u32 appid`, then `u32 size`.
  - `size` counts the bytes after the size field. The next record starts at `record_start + 8 + size`.
  - Inside the record: `u32 infoState`, `u32 lastUpdated` (unix), `u64 picsToken`, `20B sha1` of the text VDF, `u32 changeNumber`, `20B sha1` of the binary VDF, then the binary KeyValues blob.
- String table at `string_table_offset`: `u32 count`, then `count` null-terminated UTF-8 strings. This file has 9234 strings.
- Binary KV node: `u8 type`, and for every type except `0x08` a `u32` key. The key is an index into the string table. The root has no wrapper node. It is read until `0x08` and directly holds `appid`, `common`, `extended`, `config`, `depots` and `ufs`.
- Type bytes ([steam-vdf-parser types.rs](https://docs.rs/crate/steam-vdf-parser/0.1.1/source/src/binary/types.rs)):
  - `0x00` nested object
  - `0x01` inline null-terminated string (values are NOT in the string table)
  - `0x02` i32
  - `0x03` f32
  - `0x04` ptr (u32)
  - `0x05` UTF-16 string
  - `0x06` colour (u32)
  - `0x07` u64
  - `0x08` end of object

**Fields, all under `common`.** The counts are for this file.
- `type` is a string. Casing is inconsistent (`Game` 515 and `game` 48), so lowercase it before comparing. The file has 772 DLC and 184 Tool entries, so filter by type.
- `name` is present in 1612 apps.
- `review_score` is an int and `review_percentage` is an int (0-100). Both are in 1115 apps. There is **no review count**.
  - Enum: 1 Overwhelmingly Negative, 2 Very Negative, 3 Negative, 4 Mostly Negative, 5 Mixed, 6 Mostly Positive, 7 Positive, 8 Very Positive, 9 Overwhelmingly Positive, 0 none. Source: the third-party `steam-enums` EUserReviewScore (tier 2/3). A live check agreed: Half-Life 2 returned score 9 and "Overwhelmingly Positive".
- `metacritic_score` is an int. It is in only 287 apps, so absence is normal.
- `associations` is a map `"0","1",...` of `{type: "developer"|"publisher"|"franchise", name}`. It is in 1485 apps.
- `store_tags` is a map `"0"..."n"` of tag IDs, ordered by importance.
  - Names come from `GET https://api.steampowered.com/IStoreService/GetTagList/v1/?language=english`, which worked with no key. It returns `{version_hash, tags:[{tagid,name}]}`. Cache it and use `have_version_hash` to refresh.
  - `GetLocalizedNameForTags` (also `IStoreService`) works for specific IDs.
- `primary_genre` and `genres` are numeric genre IDs (`genres` is a map). I found no official ID-to-name table. Fall back to tags, or take names from the Store API.
- `steam_release_date` is a unix time in 1101 apps.
- Not in appinfo: price, review count, achievement counts. There is no `stats` section.

**Coverage and freshness.** The file holds only 1631 apps, about 563 of them games. That is well under a roughly 1000-game family library, so it is a client cache and not a full catalogue.
- The file was modified today. Per-app `lastUpdated` runs from 2026-07-21 to 2026-12-11.
- Whether a given family-shared app is present depends on whether the client has fetched it. The file is not a reliable full source.
- I could not check family coverage because I was not allowed to read the game list. See Unverified.

**Rust crate.** [`steam-vdf-parser`](https://lib.rs/crates/steam-vdf-parser) is MIT or Apache-2.0, v0.1.2 (2026-07-14), with about 1k downloads a month. It has `parse_appinfo` and detects v40 and v41. It is young. Writing our own parser is about 100 lines, and the layout above is enough. Evaluate the crate against a fixture before relying on it. Its v42 support is unknown.

## 2. Store review count and price

**Best option: `IStoreBrowseService/GetItems`.** I tested it live. It needs no key and is the call the store itself uses. It is undocumented, tier 3.
- `GET https://api.steampowered.com/IStoreBrowseService/GetItems/v1/?input_json=<urlencoded JSON>`. POST returned 405.
- Request body:
  ```
  {"ids":[{"appid":220},...],
   "context":{"language":"english","country_code":"US"},
   "data_request":{"include_basic_info":true,"include_reviews":true,"include_tag_count":20,"include_release":true}}
  ```
- **A batch of 200 appids returned 200 items in one GET.** 300 returned HTTP 400. That is probably the URL length (about 10 KB), not a count limit. I did not test 250. Use batches of about 100 (URL about 3.5 KB) to stay safe.
- Each item has:
  - `name`, `type` (int), `is_free`.
  - `reviews.summary_filtered.{review_count, percent_positive, review_score, review_score_label}`. This is the all-language count: 206221 for app 220. `summary_language_specific` is the English-only count.
  - `basic_info.publishers[].name`, `developers[].name`, `franchises[]`.
  - `tagids`, and `tags[{tagid,weight}]` with `include_tag_count`.
  - `release.steam_release_date`.
  - `best_purchase_option.{final_price_in_cents, formatted_final_price}`. There is no launch price here, only the current price.
  - `categories`.
- Rate limit: unknown. See Unverified.

**Legacy `store.steampowered.com/appreviews/<id>?json=1&num_per_page=0` is not usable now.** From this machine, it 302-redirected to the store home page, with and without a browser UA. Valve marks it deprecated in favour of `IUserReviewsService/GetAppReviews`. ([Steamworks docs](https://partner.steamgames.com/doc/store/getreviews), tier 1.)
- `GET https://api.steampowered.com/IUserReviewsService/GetAppReviews/v1/?appid=N` worked with no key.
- Its `query_summary` has `num_reviews`, `review_score`, `review_score_desc`, `total_positive`, `total_negative` and `total_reviews`. The score fields appear only on the first page and only with `review_type=all`. The default language is English.
- `num_per_page=0` seemed to be treated as the default: I got 20 reviews back, which is a heavy payload. Use `GetItems` instead. One call per app is also slow.
- Documented limits: HTTP 429 when limited, anonymous responses cached up to 10 minutes, `num_per_page` max 100.

**`appdetails`** (`store.steampowered.com/api/appdetails?appids=..&cc=us&l=en`):
- Multiple appids are rejected with HTTP 400 in the general case. I confirmed this live. SteamDB says the same ([SteamDB blog](https://steamdb.info/blog/5), tier 2).
- Exception: with `filters=price_overview`, a comma list works. Live test: `appids=220,730` returned both, and the free app 730 had `data: []`.
- Rate limit reported by developers: about 200 requests per 5 minutes per IP (SteamDB 2015, plus 2026 community posts, tier 3).
- It always returns HTTP 200, so check `success`. Always pass `cc` and `l`.
- It has no review count, but it has genres, Metacritic, price and publishers for one app at a time. Skip it unless `GetItems` leaves a gap.

## 3. Achievements

- **Local cache, free and instant.** `Steam/userdata/<id>/config/librarycache/<appid>.json` is a list of `[type, {version, data}]` pairs.
  - The `achievements` entry has `data.{nTotal, nAchieved, vecHighlight, vecUnachieved, vecAchievedHidden}`.
  - Here: 360 files, 351 with an `achievements` entry, 288 with `nTotal > 0`, 19 fully complete.
  - The same JSON has an `associations` entry with `rgDevelopers` and `rgPublishers` (name and URL).
  - File mtimes run from 2026-08-18 to 2026-12-11. It only covers apps the client has loaded, so it is partial.
  - Treat it as an undocumented format, tier 3 (my own inspection).
- **Local backup.** `appcache/stats/UserGameStats_<steamid>_<appid>.bin` and `UserGameStatsSchema_<appid>.bin`. There are 481 of each. They are binary KV with schema and unlock bitmasks. I did not decode them. They are a fallback and more work.
- **Web API**, per xpaw's [IPlayerService](https://steamapi.xpaw.me/IPlayerService) listing (undocumented, tier 2/3):
  - `IPlayerService/GetAchievementsProgress`: params `steamid`, `appids[]`, `language`, `include_unvetted_apps`. It is the best batch candidate. A GET returned 405, so it must be a POST.
  - `IPlayerService/GetTopAchievementsForGames`: `steamid`, `appids[]`, `max_achievements` (capped at 8), `language`. Its output is a top list, not a total count, so it is less suited to counts.
  - `ISteamUserStats/GetPlayerAchievements`: one app per call, with `key`, `steamid`, `appid`. Count `achieved` over the array. It needs a public profile. It is about 1000 calls.
  - xpaw lists `key` as required for all of them. Without a key, `GetTopAchievementsForGames` returned 401. Whether `access_token` (our webapi_token) is accepted is **not verified**.
  - Family-shared apps: no source found. See Unverified.

## 4. HowLongToBeat

There is no official API. The community endpoint is `POST https://howlongtobeat.com/api/search`. It has changed repeatedly:
- A late-2024 break of the Python wrapper ([issue](https://github.com/ScrappyCocco/HowLongToBeat-PythonAPI/issues/52), tier 3).
- Then a hardcoded "magic hash" scraped from the site JS.
- Now a token from `/api/search/init?t=<ms>`, sent as the `x-auth-token` header. The token includes the client IP, and a 403 means refresh the token. The latest commits are 2025-12-01 (new auth flow), 2026-03-28 (new endpoint and headers) and 2026-07-16 (refresh on 403). Source: [HowLongToBeatScraper](https://codeberg.org/jkrehm/HowLongToBeatScraper), tier 3.

Verdict: usable but fragile, and it breaks every few months. Match is by name, and the results are a fuzzy search. Keep it last, optional, behind a feature flag and a cache. I did not test it live. It may also breach HLTB's terms. Check before shipping.

## 5. Local playtime

- File: `Steam/userdata/<id>/config/localconfig.vdf`, text VDF. Path: `UserLocalConfigStore > Software > Valve > Steam > apps > <appid>`.
- Keys seen: `LastPlayed` (unix), `Playtime` (minutes), `PlaytimeDisconnected`, `Playtime2wks`. The same key may appear with different casing (a gist comment reports `playTime`), so match case-insensitively.
- This account's file: 136 app entries, 126 with `Playtime`, 132 with `LastPlayed`. That is far fewer than the library, so unplayed games have no entry.
- Whether family-shared games' playtime is stored here is not verified. See Unverified.
- The file is rewritten by Steam and can be garbled. Read it only, and read a copy.
- Alternative: `IPlayerService/GetOwnedGames` with `include_played_free_games`. It needs a key and does not list shared games unless they were played.

## Recommended load order

1. **Instant, local, no network.**
   - The collections file: existing collections.
   - `appinfo.vdf` (the full file is under 5 MB and parses in milliseconds): name, type, publishers, developers, `review_score`, `review_percentage`, `metacritic_score`, `store_tags` IDs, release date.
   - `librarycache/*.json`: achievements unlocked and total. They also hold developers and publishers.
   - `localconfig.vdf`: playtime and last played.
   - Fetch the tag-name list once and cache it (`GetTagList`, one call, no key).
2. **Network, priority 1: the family library.** `GetSharedLibraryApps` gives the app list and owners. Show the list first, with names and types where appinfo has them.
3. **Network, priority 2: store data via `IStoreBrowseService/GetItems`.** Batches of about 100 app IDs, with a few in flight. It fills in what appinfo lacks: review count, price, publishers and tags for apps missing from the cache. Fetch the apps that are visible or unclassified first.
4. **Network, priority 3: achievements** for apps with no librarycache entry, through `GetAchievementsProgress` (batched POST). Fall back to per-app `GetPlayerAchievements` only if needed.
5. **Network, priority 4: HLTB.** Lazy, only for games close to 100% or in the "To 100%" candidates.

## Unverified

- Rate limits of `GetItems` and `GetAchievementsProgress`. I made few calls and saw no 429. A load test would settle it.
- The exact max batch size of `GetItems`: 200 works, 300 gave 400 (probably URL length).
- Whether `access_token` works on `GetAchievementsProgress` and `GetTopAchievementsForGames`. It needs a real webapi_token call.
- Whether achievements work for family-shared games that the user has never played. It needs a live test.
- Whether `appinfo.vdf` and `localconfig.vdf` cover family-shared apps. I did not read the game list, so I could not intersect the two. Only the aggregate counts above are known.
- Numeric genre ID to name mapping. No authoritative source found.
- The `GetSharedLibraryApps` response fields. The xpaw page lists parameters only (`include_own`, `include_free`, `include_non_games`, `max_apps` and so on).
- Why the legacy `appreviews` URL redirects. It may be a regional or bot rule, or removal.
- Whether the `UserGameStats_*.bin` format is worth decoding.
- HLTB was not tested live, and its terms of service were not checked.
