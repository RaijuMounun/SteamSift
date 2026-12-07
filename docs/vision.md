# SteamSift: vision and scope (v0.3)

Status: approved by the user 2026-12-07 (v0.1), with the open questions answered in v0.2 and v0.3.

## Problem

The user is in a Steam Family. The shared library has close to 1000 games. Most of them are noise: games nobody plays, shovelware, and games other members bought. Sorting 1000 games into collections by hand is not realistic. Sorting them fully by rules is not trustworthy either, because rules produce false positives and false negatives.

## Goal

SteamSift proposes collections with rules. The user approves or rejects each proposal in a simple review UI. SteamSift then writes the approved result into Steam's own collections, so it shows up in the normal Steam client.

It is a personal tool. The repo is private for now. Whether to publish it is decided after the MVP is in daily use.

## Core collections (MVP)

| Collection | How a game gets in | Who decides |
|---|---|---|
| **Completed (100%)** | Every achievement is unlocked (from the achievements API). | Automatic. No review needed. |
| **To 100%** | The user picks it. SteamSift suggests candidates: games with partial achievement progress, or a short HLTB completionist time. | The user. |
| **AAA** | Rule proposal (see "Classification proposal"). | Rule, then review. |
| **Known** | Well-known games that are not AAA: big indie and AA titles. Rule proposal. | Rule, then review. |
| **Junk** | Rule proposal: few reviews and/or a low score. A normal collection, not Steam's Hidden list, so it can still be searched by name. | Rule, then review. |
| **New** | Games that entered the family library after the last saved snapshot. | Automatic in; the user takes them out. |

Collection names in Steam are Turkish: `%100'ledim`, `%100'lenecek`, `AAA`, `Bilindik`, `Çöp`, `Yeni`. Documents and code use the English names above.

A game can be added to Completed by hand even if it has no achievements. SteamSift does not block it.

### Membership and precedence (user, 2026-12-07)

1. **Completed overrides everything.** A completed game appears in Completed and nowhere else.
2. **AAA, Known and Junk exclude each other.** A game is in at most one of them.
3. **To 100% has no exclusivity rule.** It can sit next to AAA, Known or Junk.
4. **New is exclusive and waits for the user.** A new game goes into New and nowhere else, except that a game that is already completed goes straight to Completed. It leaves New only when the user decides: SteamSift shows its proposal ("this looks like AAA"), and the user approves it or moves the game elsewhere.

## Review flow

- Rules write **proposals**, not collection memberships.
- The user goes through a queue, one game at a time or in bulk, and approves, rejects or moves each game to another collection.
- **Every decision is saved and beats the rules.** A rejected proposal does not come back on the next run. A game the user placed by hand stays where it is.
- Games just under a rule threshold appear as **borderline** games, so the user can catch what the rules missed.
- Nothing is written to Steam until the user confirms a **preview** of the changes (dry-run). Every write first makes a backup.

## Classification proposal (to calibrate, not approved)

There is no official "AAA" label on Steam. The thresholds below are guesses. Pre-production should calibrate them on the real library: compute each signal for every game, look at the distribution, then pick thresholds.

- **AAA:** the publisher is on a curated list of big publishers (EA, Ubisoft, Activision Blizzard, Sony, Microsoft/Xbox, Take-Two/Rockstar/2K, Bandai Namco, Square Enix, Capcom, Sega, Warner Bros., Bethesda, CD Projekt…), **and** at least one of these holds: a high launch price, or a high review count.
- **Known:** not AAA, and the Steam review count is above a threshold. Example: 10k.
- **Junk:** the review count is below a threshold **and** the review score is low. Junk proposals always go to review. They never apply automatically.
- **Unclassified:** everything else stays out of the core collections. This group covers "games I don't care about".

Candidate data sources, to verify in pre-production:
- Steam Web API: owned games, playtime, achievements.
- Steam Store API: publisher, price, genres, review summary.
- HowLongToBeat, for the To 100% suggestions.
- Possibly Metacritic.

## View modes (later, not MVP)

The user wants other views of the library: by genre, by average review score, by Metacritic score. These are **not** Steam collections.

Steam's library has no switchable views, so these views would live **inside SteamSift's own UI**, with a button that launches the game through `steam://rungameid/<appid>`. That turns SteamSift into a small library browser. It is a real feature with its own spec, scheduled after the MVP works.

Steam's built-in sort options may already cover some of it. Check which ones exist before building the feature.

## Out of scope

- Reusing the old `SteamCollectionHelper` code. This is a fresh start.
- Publishing or distributing the tool, and multi-user support (for now).
- Steam Deck / Big Picture support. Non-Steam shortcuts.
- Writing through LevelDB.

## Risks

1. **Reading the family library.** `GetOwnedGames` returns only the caller's own games. Options:
   - query each family member's SteamID, which needs each member's game details to be public (SteamDiscountWatchdog does this);
   - `IFamilyGroupsService/GetSharedLibraryApps`, which likely needs a session token rather than an API key (unverified);
   - read the local client data.

   This is the first thing to verify, because the whole tool depends on it.
2. **Undocumented collection format.** Valve can change it again. Keep the writer behind one small, well-tested module with format checks. It refuses to write when it sees a format it does not know.
3. **Cloud sync overwriting edits.** Handle `.modified.json`. Verify on the real account, with backups, as the last step of the write-path spike.
4. **Testing against the live library.** Develop against copies of the real files as test fixtures. Only the final, confirmed step touches the real file, and only after a backup.
5. **Store API rate limits** on ~1000 lookups. Cache everything locally and fetch incrementally.

## Speed and UX (user, 2026-12-07)

Speed is the top expectation, and a polished UI/UX is the second. The UI must never wait on the network to show the library:
- Game data is cached locally and refreshed in the background.
- Cover images come from Steam's local library cache (`appcache/librarycache`) when they exist; the CDN is only a fallback. Verify the cache layout in a spike.
- Lists of ~1000 games are virtualized.
- **Progressive loading, per field (user, 2026-12-07).** No full-page loading screen, ever. Each piece of data (name, review count and summary, publisher, achievements, image) loads on its own and appears the moment it arrives, without waiting for the others. The name shows first, from local data. A missing piece shows a small placeholder in its own spot only. Reason: the user decides most games from the name alone ("GTA V" goes to AAA at a glance) or from the name plus the review count and summary ("Mixed", 40 reviews goes to Junk). Images are the least important field.
- The stack is chosen in ADR 0001.

## Open questions

None open for the vision. New questions go to `docs/decisions.md`.
