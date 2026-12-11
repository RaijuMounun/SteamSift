import { describe, expect, it } from "vitest";
import { achievements, hours, tags } from "./format";

describe("format", () => {
  it("shows achievements, and null as none", () => {
    expect(achievements({ unlocked: 3, total: 10 })).toBe("3/10");
    expect(achievements(null)).toBe("yok");
    expect(achievements(undefined)).toBe("");
  });
  it("turns minutes into hours", () => {
    expect(hours(90)).toBe("1,5 sa");
  });
  it("names tags, falling back to the id", () => {
    expect(tags([19, 5], { "19": "Action" })).toBe("Action, 5");
  });
});
