import { describe, expect, it } from "vitest";
import { Library } from "./library.svelte";

describe("Library", () => {
  it("fills fields as events arrive, in any order", () => {
    const lib = new Library();
    lib.apply({
      kind: "fields",
      values: [{ appid: 620, field: "review_count", value: 10, source: "store", fetched_at: 0 }],
    });
    expect(lib.field(620, "name")).toBeUndefined();
    lib.apply({ kind: "games", appids: [620, 220] });
    lib.apply({
      kind: "fields",
      values: [{ appid: 620, field: "name", value: "Portal 2", source: "appinfo", fetched_at: 0 }],
    });
    expect(lib.appids).toEqual([620, 220]);
    expect(lib.field(620, "name")).toBe("Portal 2");
    expect(lib.field(620, "review_count")).toBe(10);
    expect(lib.games[220]).toEqual({});
  });

  it("tracks source states and the end of a load", () => {
    const lib = new Library();
    lib.apply({ kind: "status", source: "store", state: { state: "running" } });
    lib.apply({ kind: "status", source: "store", state: { state: "done", updated: 3 } });
    lib.apply({ kind: "finished" });
    expect(lib.sources.store).toEqual({ state: "done", updated: 3 });
    expect(lib.finished).toBe(true);
  });

  it("falls back to local games when no game list arrived", () => {
    const lib = new Library();
    lib.apply({
      kind: "fields",
      values: [
        { appid: 1, field: "app_type", value: "game", source: "appinfo", fetched_at: 0 },
        { appid: 2, field: "name", value: "No type", source: "appinfo", fetched_at: 0 },
      ],
    });
    expect(lib.rows).toEqual([1]);
    lib.apply({ kind: "games", appids: [2] });
    expect(lib.rows).toEqual([2]);
  });
});
