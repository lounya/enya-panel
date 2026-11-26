import { describe, expect, it } from "vitest";
import { validPresetName } from "./preset_name";

describe("preset names", () => {
  it("accepts printable ASCII with internal spaces", () => {
    for (const name of ["Dread", "Lead-1", "AC/DC", "Rock&Roll", "A  B", "A.B_C#D+E'F"]) {
      expect(validPresetName(name)).toBe(true);
    }
  });
  it("rejects an empty name", () => {
    expect(validPresetName("")).toBe(false);
  });
  it("rejects a name longer than 16 characters", () => {
    expect(validPresetName("ABCDEFGHIJKLMNOPQ")).toBe(false);
  });
  it("rejects leading whitespace", () => {
    expect(validPresetName(" Dread")).toBe(false);
  });
  it("rejects trailing whitespace", () => {
    expect(validPresetName("Dread ")).toBe(false);
  });
  it("rejects non-ASCII characters", () => {
    expect(validPresetName("Гитара")).toBe(false);
  });
  it("rejects control characters", () => {
    expect(validPresetName("A\tB")).toBe(false);
    expect(validPresetName("A\nB")).toBe(false);
  });
});
