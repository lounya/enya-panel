import type { StateIssue } from "./api/StateIssue";

export function getPath(state: unknown, path: string): unknown {
  let current = state;
  for (const segment of path.split(".")) {
    if (current === null || typeof current !== "object") {
      return undefined;
    }
    current = (current as Record<string, unknown>)[segment];
  }
  return current;
}

export function statePathsAvailable(
  state: unknown,
  missing: StateIssue[],
  paths: string[],
): boolean {
  return paths.every((path) => {
    const value = getPath(state, path);
    if (value === undefined || value === null) {
      return false;
    }
    return !missing.some((issue) => issue.paths.includes(path));
  });
}
