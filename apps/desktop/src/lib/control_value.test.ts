import { describe, expect, it } from "vitest";
import { formatControlValue, missingEnumValue } from "./control_value";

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

describe("missingEnumValue", () => {
  const options = [{ value: "0" }, { value: "30" }, { value: "60" }, { value: "120" }];

  it("returns null when the device value is an option", () => {
    expect(missingEnumValue(options, 30)).toBeNull();
  });

  it("returns the raw value when the device reports an out-of-set value", () => {
    expect(missingEnumValue(options, 45)).toBe("45");
  });

  it("returns null when there is no device value", () => {
    expect(missingEnumValue(options, null)).toBeNull();
  });
});
