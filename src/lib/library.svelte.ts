import type { Field, GameFields, LoadEvent, SourceState } from "./types";

/** The library as the UI knows it: filled in field by field as events arrive. */
export class Library {
  /** Games to show, in display order. */
  appids = $state<number[]>([]);
  /** Fields per game. Each cell reads only its own field, so cells update one by one. */
  games = $state<Record<number, GameFields>>({});
  tagNames = $state<Record<string, string>>({});
  sources = $state<Record<string, SourceState>>({});
  finished = $state(false);

  apply(event: LoadEvent): void {
    switch (event.kind) {
      case "games":
        this.appids = event.appids;
        for (const id of event.appids) this.games[id] ??= {};
        break;
      case "fields":
        for (const v of event.values) {
          (this.games[v.appid] ??= {})[v.field] = v.value;
        }
        break;
      case "tag_names":
        this.tagNames = { ...this.tagNames, ...event.tags };
        break;
      case "status":
        this.sources[event.source] = event.state;
        break;
      case "finished":
        this.finished = true;
        break;
    }
  }

  /**
   * Rows to show: the game list when one arrived (family list or cache). Without one (no family
   * token on the first run), every game with local data, so the user still sees something.
   */
  rows = $derived.by(() =>
    this.appids.length > 0
      ? this.appids
      : Object.keys(this.games)
          .map(Number)
          .filter((id) => this.games[id]?.app_type === "game"),
  );

  field(appid: number, field: Field): unknown {
    return this.games[appid]?.[field];
  }
}
