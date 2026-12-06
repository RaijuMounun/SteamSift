# SteamSift

Personal tool that proposes Steam library collections with rules, lets the user review them, and writes the result into Steam's collections. Private repo.

- Read `docs/decisions.md` at the start of every conversation and after every context compaction. Record each decision there when it is made.
- Phase: pre-production. Vision draft in `docs/vision.md`. No code before the vision is approved and the first spec exists.
- Specs go in `docs/specs/`, ADRs in `docs/adr/`. The user approves every spec and design before implementation.
- Never write to the user's real Steam files during development: work on copies. A real write needs a backup first and the user's go-ahead.
- Keep the main context small: send heavy reading to one subagent that writes its result to a file and returns a short summary.
