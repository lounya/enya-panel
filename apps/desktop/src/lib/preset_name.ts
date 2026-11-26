const NAME_MAX_LEN = 16;

export function validPresetName(name: string): boolean {
  if (name.length === 0 || name.length > NAME_MAX_LEN) {
    return false;
  }
  for (const character of name) {
    const code = character.codePointAt(0) ?? 0;
    if (code < 0x20 || code > 0x7e) {
      return false;
    }
  }
  return name === name.trim();
}
