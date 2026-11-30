export function trapFocus(node: HTMLElement) {
  const items = () =>
    Array.from(
      node.querySelectorAll<HTMLElement>(
        'button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex]:not([tabindex="-1"])',
      ),
    ).filter((element) => element.getClientRects().length > 0);
  const onKeydown = (event: KeyboardEvent) => {
    if (event.key !== "Tab") {
      return;
    }
    const focusable = items();
    if (focusable.length === 0) {
      return;
    }
    const first = focusable[0];
    const last = focusable[focusable.length - 1];
    const active = document.activeElement;
    if (!active || !node.contains(active)) {
      event.preventDefault();
      (event.shiftKey ? last : first).focus();
    } else if (event.shiftKey && active === first) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && active === last) {
      event.preventDefault();
      first.focus();
    }
  };
  node.addEventListener("keydown", onKeydown);
  items()[0]?.focus();
  return {
    destroy() {
      node.removeEventListener("keydown", onKeydown);
    },
  };
}
