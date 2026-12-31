import { useQuery, useMutation, useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import {
  createContext,
  useCallback,
  type ReactNode,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { resetRemovedMutationObservers } from "./account-mutations";
import { forgetSignedOutStorage } from "./account-storage";
import {
  leaveSignedOutAccount,
  useAccountInOtherWindows,
  useAccountTurn,
} from "./account-switch";
import authClient from "./auth-client";
import { tellOutboxCleared } from "./outbox-cleared";
import { AvailableProviders } from "@/lib/integrations/availability";
import type { DashboardUser } from "./dashboard-bootstrap";
import { authQueryOptions } from "./queries";
import { returnPath } from "./return-path";
import { outbox } from "@/lib/outbox/outbox";

/** How long signing out waits for saves that are still on this device. */
const OUTBOX_SIGN_OUT_MS = 4000;

type AuthContextValue = {
  user: DashboardUser | null;
  isLoading: boolean;
  /** Goes up when another account signs in: the `key` of what it may not see. */
  accountTurn: number;
  /** Another account signed in, and its pages are not loaded yet. */
  switchingAccount: boolean;
  /**
   * A page that was loaded for an account tells who. Without it, a first
   * lookup that failed would make the next account look like the first one.
   */
  pageLoadedFor: (userId: string) => void;
  signIn: {
    email: (params: { email: string; password: string }) => Promise<void>;
  };
  signOut: () => Promise<void>;
};

const AuthContext = createContext<AuthContextValue | undefined>(undefined);

export function AuthProvider({
  children,
  client = authClient,
}: {
  children: ReactNode;
  client?: typeof authClient;
}) {
  const queryClient = useQueryClient();
  const router = useRouter();
  useLayoutEffect(
    () => resetRemovedMutationObservers(queryClient),
    [queryClient]
  );
  // A broadcast after the loader finished invalidates an inactive query.
  // Remember its old identity for switching and sign-out, but never display
  // or announce it until the mount refetch succeeds. Later refresh failures
  // still leave an already mounted draft intact.
  const [checking, setChecking] = useState(
    () => queryClient.getQueryState(["user"])?.isInvalidated === true
  );
  const {
    data: user,
    isLoading,
    isError,
    isFetching,
    isSuccess,
    refetch,
  } = useQuery({
    ...authQueryOptions(),
    retry: false,
    throwOnError: false,
  });

  const recheck = useCallback(() => setChecking(true), []);
  // A previous successful fetch cannot vouch for a new broadcast. Query
  // invalidation persists through failures until a fresh answer arrives.
  if (
    checking &&
    isSuccess &&
    !isFetching &&
    queryClient.getQueryState(["user"])?.isInvalidated === false
  )
    setChecking(false);

  // Another tab can sign out and in as someone else. This tab hears of it
  // when it asks who is signed in again.
  const userId = user?.id ?? null;
  const {
    turn: accountTurn,
    switching: switchingAccount,
    loadedFor: pageLoadedFor,
  } = useAccountTurn(userId);
  // Query errors retain the previous value and leave a draft intact.
  const signedOut = user === null && !checking;
  // Initial anonymous visits and failed lookups must stay silent.
  useAccountInOtherWindows(checking ? undefined : user?.id, recheck);
  const wasSignedIn = useRef(false);
  const rememberPage = useCallback(
    (id: string) => {
      wasSignedIn.current = true;
      pageLoadedFor(id);
    },
    [pageLoadedFor]
  );
  const [leaving, setLeaving] = useState(false);
  useLayoutEffect(() => {
    if (userId) {
      wasSignedIn.current = true;
    } else if (signedOut && wasSignedIn.current) {
      wasSignedIn.current = false;
      setLeaving(true);
      // A navigation that discovered the 401 may already have redirected.
      // Keep the destination requested before the session expired.
      const { pathname, href, search } = router.state.location;
      const target =
        pathname === "/"
          ? search.redirect
          : pathname.startsWith("/dashboard")
            ? href
            : undefined;
      void leaveSignedOutAccount(
        queryClient,
        router,
        typeof target === "string" ? returnPath(target) : undefined
      ).finally(() => setLeaving(false));
    }
  }, [userId, signedOut, queryClient, router]);
  // The session can also have ended while no window was open, for example
  // with "Sign out everywhere else" on another device.
  useEffect(() => {
    if (signedOut) {
      tellOutboxCleared(forgetSignedOutStorage());
    }
  }, [signedOut]);

  const signInEmailMutation = useMutation({
    mutationFn: async ({
      email,
      password,
    }: {
      email: string;
      password: string;
    }) => {
      const result = await client.signIn.email({
        email,
        password,
      });
      if (result.error) {
        throw new Error(result.error.message);
      }
      return result;
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["user"] });
      window.location.assign(signInReturnPath());
    },
  });

  const signOutMutation = useMutation({
    mutationFn: async () => {
      // Signing out clears what still waits here, so it gets one more chance.
      await outbox.settle(OUTBOX_SIGN_OUT_MS);
      const result = await client.signOut();
      // Leaving as if it worked would keep the session open unseen.
      if (result?.error) {
        throw new Error(result.error.message || "Couldn't sign you out");
      }
    },
    onSuccess: async () => {
      wasSignedIn.current = false;
      setLeaving(true);
      // Forget any in-flight answer before setting the confirmed sign-out.
      await queryClient.cancelQueries({ queryKey: ["user"] });
      queryClient.setQueryData(["user"], null);
      try {
        await leaveSignedOutAccount(queryClient, router);
      } finally {
        setLeaving(false);
      }
    },
  });

  if (checking) {
    return isError && !isFetching ? (
      <div role="alert">
        Could not check your session.{" "}
        <button type="button" onClick={() => void refetch()}>
          Try again
        </button>
      </div>
    ) : null;
  }

  const value: AuthContextValue = {
    user: user || null,
    isLoading,
    accountTurn,
    switchingAccount,
    pageLoadedFor: rememberPage,
    signIn: {
      email: async (params) => {
        await signInEmailMutation.mutateAsync(params);
      },
    },
    signOut: async () => {
      await signOutMutation.mutateAsync();
    },
  };

  return (
    <AuthContext.Provider value={value}>
      {leaving ? null : switchingAccount ? (
        <p className="text-muted-foreground text-sm" role="status">
          Loading…
        </p>
      ) : (
        <AvailableProviders.Provider value={user?.availableProviders ?? []}>
          {children}
        </AvailableProviders.Provider>
      )}
    </AuthContext.Provider>
  );
}

export function signInReturnPath(): string {
  const redirect = new URLSearchParams(window.location.search).get("redirect");
  return returnPath(redirect ?? "");
}

export function useAuth() {
  const context = useContext(AuthContext);
  if (context === undefined) {
    throw new Error("useAuth must be used within an AuthProvider");
  }
  return context;
}
