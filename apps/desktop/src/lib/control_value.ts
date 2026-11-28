export function formatControlValue(value: number | null, unit?: string): string {
  if (value === null) {
    return "-";
  }
  return `${value}${unit ?? ""}`;
}

export function missingEnumValue(
  options: { value: string }[],
  current: number | null,
): string | null {
  if (current === null) {
    return null;
  }
  const value = String(current);
  return options.some((option) => option.value === value) ? null : value;
}
