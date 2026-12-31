const repository = "https://github.com/kamille-app/kamille";

/**
 * Pin release links to the deployed commit, leaving local builds unpinned.
 * A modified version names its own source instead, as the license asks.
 */
export function sourceCodeUrl(revision?: string, modified?: string): string {
  if (revision && !/^[0-9a-f]{40}(?:[0-9a-f]{24})?$/i.test(revision)) {
    throw new Error(
      "VITE_KAMILLE_REVISION must be a full 40- or 64-digit Git SHA"
    );
  }
  if (modified) {
    if (
      !modified.startsWith("https://") ||
      !URL.canParse(modified) ||
      new URL(modified).username
    ) {
      throw new Error("VITE_KAMILLE_SOURCE_URL must be a public HTTPS address");
    }
    return modified;
  }
  return revision ? `${repository}/tree/${revision.toLowerCase()}` : repository;
}
