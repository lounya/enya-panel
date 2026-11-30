import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import {
  libraryCapabilities,
  libraryCreate,
  libraryUpdate,
} from "./daemon";

beforeEach(() => {
  invoke.mockReset();
  invoke.mockResolvedValue({ type: "ok" });
});

describe("library editor daemon wrappers", () => {
  it("sends capabilities with a nullable preset id", async () => {
    await libraryCapabilities("id-1");
    expect(invoke).toHaveBeenCalledWith("library_capabilities", {
      presetId: "id-1",
    });
    await libraryCapabilities(null);
    expect(invoke).toHaveBeenCalledWith("library_capabilities", {
      presetId: null,
    });
  });

  it("sends update with the expected timestamp", async () => {
    const tone = { dry: { switch: 0, level: 100 } };
    await libraryUpdate("id-1", tone as never, "2026-11-30T12:00:00Z");
    expect(invoke).toHaveBeenCalledWith("library_update", {
      id: "id-1",
      tone,
      expectedUpdatedAt: "2026-11-30T12:00:00Z",
    });
  });

  it("sends create with an optional tone", async () => {
    await libraryCreate("New", null);
    expect(invoke).toHaveBeenCalledWith("library_create", {
      name: "New",
      tone: null,
    });
  });
});
