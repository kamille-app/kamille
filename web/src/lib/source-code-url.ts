const repository = "https://github.com/kamille-app/kamille";

/** Pin release links to the deployed commit, leaving local builds unpinned. */
export function sourceCodeUrl(revision?: string): string {
  if (!revision) return repository;
  if (!/^[0-9a-f]{40}(?:[0-9a-f]{24})?$/i.test(revision)) {
    throw new Error(
      "VITE_KAMILLE_REVISION must be a full 40- or 64-digit Git SHA"
    );
  }
  return `${repository}/tree/${revision.toLowerCase()}`;
}
