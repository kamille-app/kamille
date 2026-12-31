/**
 * Which messages of `unsaved-changes` are on the page. Signing out closes
 * them on every page, public ones too, which do not load the message code.
 */
const shown = new Map<string, () => void>();
let forgotten = 0;

/** Changes each time the person these messages are for is signed out. */
export function unsavedTurn(): number {
  return forgotten;
}

export function rememberUnsaved(id: string, close: () => void): void {
  shown.set(id, close);
}

/** The person these messages are for is no longer the one signed in. */
export function forgetUnsaved(): void {
  forgotten += 1;
  for (const close of shown.values()) {
    close();
  }
  shown.clear();
}
