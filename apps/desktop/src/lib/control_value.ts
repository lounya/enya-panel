export function formatControlValue(value: number | null, unit?: string): string {
  if (value === null) {
    return "-";
  }
  return `${value}${unit ?? ""}`;
}
