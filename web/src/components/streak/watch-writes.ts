/**
 * Tells `onWrite` about every change the page made, once the server said it
 * went well. Food, tasks, workouts, films, books and the Feed each send
 * their own, so this listens where they all pass, instead of in each of them.
 * Returns what stops it.
 */
export function watchWrites(
  onWrite: (method: string, pathname: string) => void
): () => void {
  const send = window.fetch;
  let watching = true;
  const watched = async (input: RequestInfo | URL, init?: RequestInit) => {
    const response = await send.call(window, input, init);
    if (watching && response.ok) {
      const request = input instanceof Request ? input : undefined;
      const method = init?.method ?? request?.method ?? "GET";
      const page = new URL(document.baseURI);
      const url = new URL(request?.url ?? String(input), page);
      if (method !== "GET" && url.origin === page.origin) {
        onWrite(method, url.pathname);
      }
    }
    return response;
  };
  window.fetch = watched as typeof fetch;
  return () => {
    watching = false;
    // Something else may have wrapped it since, which then keeps this one.
    if (window.fetch === watched) {
      window.fetch = send;
    }
  };
}
