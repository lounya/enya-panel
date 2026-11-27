export function formatBpm(wire: number): string {
  return `${wire + 40} BPM`;
}

export function parseBpm(ui: string): number {
  const value = Number(ui);
  if (!Number.isFinite(value)) {
    return 0;
  }
  return Math.min(260, Math.max(40, value)) - 40;
}
