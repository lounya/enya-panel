import { m } from "./paraglide/messages.js";
import { getLocale, setLocale } from "./paraglide/runtime.js";

export type PanelLocale = "en" | "ru";

const localeStorageKey = "enya-panel.locale";

export function labelFor(id: string, params?: Record<string, string>): string {
  if (Object.hasOwn(m, id)) {
    const messages = m as unknown as Record<
      string,
      (params?: Record<string, string>) => string
    >;
    return messages[id]?.(params) ?? id;
  }
  return id;
}

export function currentLocale(): PanelLocale {
  return getLocale() === "ru" ? "ru" : "en";
}

export function storedLocale(): PanelLocale | null {
  try {
    const value = globalThis.localStorage?.getItem(localeStorageKey);
    return value === "en" || value === "ru" ? value : null;
  } catch {
    return null;
  }
}

export function applyLocale(locale: PanelLocale): void {
  setLocale(locale, { reload: false });
  try {
    globalThis.localStorage?.setItem(localeStorageKey, locale);
  } catch {
    // a denied storage quota must not break the toggle
  }
}

export function initialLocale(): PanelLocale {
  const stored = storedLocale();
  if (stored) {
    setLocale(stored, { reload: false });
    return stored;
  }
  return currentLocale();
}

export function invalidToneReason(
  reason: "missing" | "range" | "enum",
): string {
  if (reason === "missing") {
    return labelFor("library_editor_invalid_missing");
  }
  if (reason === "range") {
    return labelFor("library_editor_invalid_range");
  }
  return labelFor("library_editor_invalid_enum");
}
