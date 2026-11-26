import { describe, expect, it } from "vitest";
import { formatControlValue } from "./control_value";

describe("formatControlValue", () => {
  it("shows a dash when the state value is missing", () => {
    expect(formatControlValue(null)).toBe("-");
    expect(formatControlValue(null, "%")).toBe("-");
  });

  it("shows the real value with its unit", () => {
    expect(formatControlValue(0)).toBe("0");
    expect(formatControlValue(51, "%")).toBe("51%");
  });
});
