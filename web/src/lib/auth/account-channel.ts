import type { QueryClient } from "@tanstack/react-query";

// On a direct dashboard visit the loader can run before AuthProvider mounts.
// Share one listener so the loader and the provider don't restart each other.
const channels = new WeakMap<
  QueryClient,
  {
    channel: BroadcastChannel;
    listeners: number;
    handoff?: () => void;
    onChange?: () => void;
  }
>();

export function watchAccount(
  client: QueryClient,
  announce?: string | null,
  onChange?: () => void
): (() => void) | undefined {
  if (typeof BroadcastChannel === "undefined") {
    return;
  }
  let entry = channels.get(client);
  if (!entry) {
    const channel = new BroadcastChannel("kamille.account");
    entry = { channel, listeners: 0 };
    channels.set(client, entry);
    const active = entry;
    channel.onmessage = ({ data }) => {
      const queryKey = ["user"];
      const query = client
        .getQueryCache()
        .find<{ id: string } | null>({ queryKey });
      if (!query) return;
      const { data: user, fetchStatus } = query.state;
      const changed = data !== (user === null ? null : user?.id);
      if (changed) active.onChange?.();
      if (fetchStatus !== "idle") {
        // Invalidation alone joins the initial fetch. Replace it synchronously
        // so TanStack hands every waiter (including beforeLoad) the new promise.
        // A normal cancellation could instead resolve to the previous user.
        void query.cancel({ silent: true, revert: true });
        if (changed) query.invalidate();
        void query.fetch().catch(() => {
          // The observer and any waiting loader handle the lookup error.
        });
      } else if (changed) {
        void client.invalidateQueries({ queryKey });
      }
    };
  }
  entry.listeners++;
  if (onChange) entry.onChange = onChange;
  entry.handoff?.();
  if (announce !== undefined) {
    entry.channel.postMessage(announce);
  }
  return () => {
    if (onChange && entry.onChange === onChange) delete entry.onChange;
    if (--entry.listeners === 0) {
      entry.channel.close();
      channels.delete(client);
    }
  };
}

/** A direct visit can spend time in child loaders before the provider mounts.
 * Keep its channel until the provider subscribes, or the query is discarded. */
export function watchBootstrap(client: QueryClient) {
  if (typeof window === "undefined" || channels.has(client)) return;
  const cache = client.getQueryCache();
  const query = cache.find({ queryKey: ["user"], exact: true });
  if (!query) return;
  const stop = watchAccount(client);
  const entry = channels.get(client);
  if (!stop || !entry) return;
  const unsubscribe = cache.subscribe((event) => {
    if (event.type === "removed" && event.query === query) entry.handoff?.();
  });
  entry.handoff = () => {
    delete entry.handoff;
    unsubscribe();
    stop();
  };
}
