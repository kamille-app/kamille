/** There is no connection, so nothing was asked for. */
export class OfflineError extends Error {
  constructor() {
    super("No connection");
    this.name = "OfflineError";
  }
}

/** Code that loads the first time something needs it. */
export type OnDemand<T> = {
  /** What was loaded, or null before that. */
  readonly loaded: T | null;
  load: () => Promise<T>;
  /** Starts the download for someone who may need it. Says nothing. */
  early: () => void;
};

/**
 * Some browsers remember that a file could not be loaded and never ask for it
 * again until the page is reloaded. So without a connection this does not even
 * try, and works once the connection is back.
 */
export function onDemand<T>(get: () => Promise<T>): OnDemand<T> {
  let loaded: T | null = null;
  let loading: Promise<T> | null = null;
  const load = () => {
    if (loaded !== null) return Promise.resolve(loaded);
    if (!navigator.onLine) return Promise.reject(new OfflineError());
    loading ??= get().then(
      (value) => (loaded = value),
      (error: unknown) => {
        loading = null;
        throw error;
      }
    );
    return loading;
  };
  return {
    get loaded() {
      return loaded;
    },
    load,
    early: () => void load().catch(() => {}),
  };
}

/** What to tell someone who pressed a button whose code did not load. */
export function notLoadedText(error: unknown): string {
  return error instanceof OfflineError
    ? "You're offline. Connect to the internet and try again."
    : "This didn't load. Check your connection, or reload the page.";
}
