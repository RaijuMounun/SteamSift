import { describe, expect, it } from "vitest";
import { formatVersion } from "./version";

describe("formatVersion", () => {
  it("adds a v prefix", () => {
    expect(formatVersion("0.1.0")).toBe("v0.1.0");
  });
  it("keeps an existing prefix", () => {
    expect(formatVersion("v0.1.0")).toBe("v0.1.0");
  });
});
