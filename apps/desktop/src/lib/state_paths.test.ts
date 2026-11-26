import { describe, expect, it } from "vitest";
import type { StateIssue } from "./api/StateIssue";
import { getPath, statePathsAvailable } from "./state_paths";

const state: Record<string, unknown> = {
  mixer: { switch: 1, type: 2, gt_in: 3, channels: { line_out: 50, line_in: 60, otg: 70, mic: 80, hp: 90, bt: 40, gt: 30 } },
};
const missing: StateIssue[] = [{ paths: ["mixer.channels.line_out"], reason: "timeout" }];

describe("state paths", () => {
  it("resolves nested paths", () => {
    expect(getPath(state, "mixer.channels.line_out")).toBe(50);
    expect(getPath(state, "mixer.type")).toBe(2);
  });
  it("treats an absent path as unavailable", () => {
    expect(statePathsAvailable({ mixer: { switch: 1, type: 2, gt_in: 3, channels: null } }, [], ["mixer.channels.line_out"])).toBe(false);
  });
  it("treats a zero value as present", () => {
    expect(statePathsAvailable({ ...state, mixer: { ...(state.mixer as Record<string, unknown>), switch: 0 } }, [], ["mixer.switch"])).toBe(true);
  });
  it("treats a path listed in missing as unavailable", () => {
    expect(statePathsAvailable(state, missing, ["mixer.channels.line_out"])).toBe(false);
  });
});
