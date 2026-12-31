import { type QueryClient, useQueryClient } from "@tanstack/react-query";
import { type AnyRouter, useRouter } from "@tanstack/react-router";
import { useCallback, useEffect, useLayoutEffect, useState } from "react";
import { forgetUnsaved } from "@/lib/unsaved-changes";
import { watchAccount } from "./account-channel";
import { forgetAccountMutations } from "./account-mutations";
import { forgetSignedOutStorage } from "./account-storage";
import { tellOutboxCleared } from "./outbox-cleared";

const isAccountData = (query: { queryKey: readonly unknown[] }) =>
  query.queryKey[0] !== "user";

/** Clear now, then again after the router caches the page it just left. */
export async function leaveSignedOutAccount(
  queryClient: QueryClient,
  router: Pick<AnyRouter, "clearCache" | "navigate">,
  redirect?: string
): Promise<void> {
  // Reuse this tab's channel so the sender doesn't restart its own lookup.
  const stop = watchAccount(queryClient, null);
  stop?.();
  forgetAccountMutations(queryClient);
  const clear = () => {
    router.clearCache();
    queryClient.removeQueries({ predicate: isAccountData });
    tellOutboxCleared(forgetSignedOutStorage());
  };
  forgetUnsaved();
  clear();
  try {
    await router.navigate({
      to: "/",
      replace: true,
      ignoreBlocker: true,
      ...(redirect && { search: { redirect } }),
    });
  } finally {
    clear();
  }
}

/**
 * Forgets what this tab loaded for another account, and asks again for what
 * is on screen. Most answers are kept under a name without an account in it,
 * some of them for minutes. Done once the open page has its loader data anew.
 */
export function forgetOtherAccount(
  queryClient: QueryClient,
  router: Pick<AnyRouter, "clearCache" | "invalidate">
): Promise<void> {
  forgetAccountMutations(queryClient);
  // This also drops what another window kept for the new account. The server
  // has all of that, and unsent work stays.
  forgetSignedOutStorage();
  // Pages that were left or preloaded, then the one that is open. `sync` waits
  // for its loaders, which otherwise run on behind the old data.
  router.clearCache();
  const loaded = router.invalidate({ sync: true });
  queryClient.removeQueries({
    predicate: (query) =>
      isAccountData(query) && query.getObserversCount() === 0,
  });
  // Removing one that is on screen would leave its last answer there.
  void queryClient.resetQueries({ predicate: isAccountData });
  return loaded;
}

/**
 * Counts the times this tab went over to another account. `switching` is true
 * from the first draw that knows of the new account until the pages have been
 * loaded for it. What a page holds itself (a half-typed form, a picked photo,
 * a started workout) is forgotten by not drawing it meanwhile, and by drawing
 * it as a new one, with the count as its `key`, after. "Nobody" is no other
 * account: a lookup that failed answers that too.
 */
export function useAccountTurn(userId: string | null): {
  turn: number;
  switching: boolean;
  /** Says whose page is open, while the lookup has not named anyone yet. */
  loadedFor: (id: string) => void;
} {
  const queryClient = useQueryClient();
  const router = useRouter();
  const [account, setAccount] = useState({
    id: userId,
    turn: 0,
    switching: false,
  });
  if (userId !== null && userId !== account.id) {
    setAccount(
      account.id === null
        ? { ...account, id: userId }
        : { id: userId, turn: account.turn + 1, switching: true }
    );
  }
  const { turn } = account;
  // Before the pages that go away say, in their own cleanup, what they could
  // not save.
  useLayoutEffect(() => {
    if (turn > 0) {
      forgetUnsaved();
    }
  }, [turn]);
  useEffect(() => {
    if (turn === 0) {
      return;
    }
    const done = () =>
      setAccount((now) =>
        now.turn === turn ? { ...now, switching: false } : now
      );
    // A page that failed to load is drawn too: it says so itself.
    forgetOtherAccount(queryClient, router).then(done, done);
  }, [turn, queryClient, router]);
  const loadedFor = useCallback((id: string) => {
    setAccount((now) => (now.id === null ? { ...now, id } : now));
  }, []);
  return { turn, switching: account.switching, loadedFor };
}

/**
 * Tells this browser's other windows who is signed in here, and asks the
 * server again when one of them names someone else. Without it a window that
 * stays in view beside another hears of an account switch only once it has
 * been hidden. A message is only a reason to ask: what it says is not used.
 */
export function useAccountInOtherWindows(
  userId: string | undefined,
  onChange: () => void
): void {
  const queryClient = useQueryClient();
  useEffect(
    () => watchAccount(queryClient, userId, onChange),
    [queryClient, userId, onChange]
  );
}

/**
 * Whether a page's loader data is still the one another account was looking
 * at. It stays until the loader has run again, and a query that starts from
 * it goes back to it when it is reset.
 */
export function useLoadedForOtherAccount(
  loaded: unknown,
  userId: string | null
): boolean {
  const [first, setFirst] = useState({ loaded, userId });
  if (first.loaded !== loaded || (first.userId === null && userId !== null)) {
    setFirst({ loaded, userId });
    return false;
  }
  return userId !== null && first.userId !== null && first.userId !== userId;
}
