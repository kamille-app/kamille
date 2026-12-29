import {
  CancelledError,
  type Mutation,
  type QueryClient,
} from "@tanstack/react-query";

/**
 * Clearing the cache alone leaves running mutations free to call onSuccess,
 * roll back a snapshot in onError, or invalidate a new account's queries.
 * TanStack reads the mutation's options again at each of those steps. Replace
 * them before clearing, including the write itself if it was waiting to start.
 */
export function forgetAccountMutations(client: QueryClient): void {
  const cache = client.getMutationCache();
  for (const mutation of cache.getAll()) {
    if (mutation.state.status === "pending") {
      mutation.setOptions({
        mutationFn: () => Promise.reject(new CancelledError({ silent: true })),
      });
    }
  }
  cache.clear();
}

/**
 * Each useMutation observer owns its current mutation and any callbacks
 * passed to mutate(). Detach it when that mutation is cleared, or a hook
 * that stays mounted can put its callbacks back on the next render.
 */
export function resetRemovedMutationObservers(client: QueryClient) {
  const resets = new WeakMap<Mutation, () => void>();
  const cache = client.getMutationCache();
  return cache.subscribe((event) => {
    // A hidden component may subscribe again after the cache was cleared.
    if (
      (event.type === "observerAdded" ||
        event.type === "observerOptionsUpdated") &&
      event.mutation &&
      !cache.has(event.mutation)
    ) {
      event.observer.reset();
      return;
    }
    if (event.type === "observerAdded") {
      resets.set(event.mutation, () => event.observer.reset());
    } else if (event.type === "observerRemoved") {
      resets.delete(event.mutation);
    } else if (event.type === "removed") {
      resets.get(event.mutation)?.();
    }
  });
}
