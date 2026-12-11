# Recorded HTTP responses

Tests never call the network (spec 002, section 6); they read these files.

- `store-getitems.json`, `store-taglist.json`: real public responses (taglist trimmed), recorded 2026-12-11.
- `family-*.json`, `achievements-*.json`: hand-written from the documented fields
  (`docs/research/2026-12-07-spike-write-path-and-family.md`), with fake IDs. Replace them with
  sanitized real responses once the user's token and key are available (spec 002, section 7).
