import {
  focusManager,
  QueryClient,
  QueryObserver,
} from "@tanstack/react-query";
import { waitFor } from "@testing-library/dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { watchAccount } from "./account-channel";
import { authQueryOptions } from "./queries";
import { Route } from "@/routes/dashboard";

const zoneChecked = vi.hoisted(() => vi.fn(() => false));
vi.mock("@/components/layout/TimeZoneSync", () => ({
  timeZoneCheckedThisLoad: zoneChecked,
  TimeZoneSync: () => null,
}));
vi.mock("@/components/layout/AppShell", () => ({ AppShell: () => null }));

const sam = { id: "sam", name: "Sam", email: "sam@example.com" };
const fetchMock = vi.fn<typeof fetch>();
const queryClient = new QueryClient();
const href = "/dashboard/health?tab=food&add=true";
const load = async () => {
  const options = Route.options as unknown as {
    beforeLoad: (opts: {
      context: { queryClient: QueryClient };
      location: { href: string };
    }) => Promise<object | undefined>;
    loader: {
      handler: (opts: {
        context: object;
        location: { href: string };
      }) => Promise<unknown>;
    };
  };
  const location = { href };
  const context = await options.beforeLoad({
    context: { queryClient },
    location,
  });
  return options.loader.handler({ context: context ?? {}, location });
};

beforeEach(() => {
  vi.stubGlobal("fetch", fetchMock);
});
afterEach(() => {
  queryClient.clear();
  vi.unstubAllGlobals();
  vi.resetAllMocks();
});

it("keeps only the server's provider list across session changes", async () => {
  for (const availableProviders of [["hevy"], []]) {
    fetchMock.mockResolvedValueOnce(
      Response.json({ user: sam, availableProviders })
    );
    const account = await queryClient.fetchQuery(authQueryOptions());
    expect(account?.availableProviders).toEqual(availableProviders);
  }
});

it("redirects an aborted preload without requesting an account", async () => {
  const loader = Route.options.loader as {
    handler: (opts: {
      context: object;
      location: { href: string };
    }) => Promise<unknown>;
  };
  await expect(
    loader.handler({ context: {}, location: { href } })
  ).rejects.toMatchObject({
    options: { to: "/", search: { redirect: href } },
  });
  expect(fetchMock).not.toHaveBeenCalled();
});

it("shares an in-flight session lookup and asks again after a switch", async () => {
  fetchMock.mockResolvedValueOnce(
    Response.json({ user: sam, storedTimeZone: "UTC" })
  );
  const pending = queryClient.fetchQuery(authQueryOptions());
  expect(await load()).toEqual({ user: sam, storedTimeZone: "UTC" });
  expect(await pending).toMatchObject(sam);
  expect(fetchMock).toHaveBeenCalledExactlyOnceWith(
    "/api/dashboard/bootstrap",
    {
      cache: "no-store",
      credentials: "same-origin",
      mode: "same-origin",
      redirect: "error",
      signal: expect.any(AbortSignal),
    }
  );
  const ben = { id: "ben", name: "Ben", email: "ben@example.com" };
  fetchMock.mockResolvedValueOnce(
    Response.json({ user: ben, storedTimeZone: null })
  );
  expect(await load()).toEqual({ user: ben, storedTimeZone: null });
  expect(queryClient.getQueryData(["user"])).toMatchObject(ben);
});

it("keeps a pending dashboard check alive across an auth provider remount", async () => {
  const pending = Promise.withResolvers<Response>();
  fetchMock.mockReturnValueOnce(pending.promise);
  const navigation = load();
  await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
  const provider = new QueryObserver(queryClient, authQueryOptions());
  const stop = provider.subscribe(() => {});
  stop();
  const signal = fetchMock.mock.calls[0]?.[1]?.signal;
  expect(signal?.aborted).toBe(false);
  pending.resolve(Response.json({ user: sam }));
  expect(await navigation).toMatchObject({ user: sam });
  expect(
    queryClient
      .getQueryCache()
      .find({ queryKey: ["user"] })
      ?.getObserversCount()
  ).toBe(0);
});

it.each(["initial", "refresh"])(
  "replaces a pending %s bootstrap for the loader and every waiter on a broadcast",
  async (phase) => {
    const other = new BroadcastChannel("kamille.account");
    const old = Promise.withResolvers<Response>();
    const fresh = Promise.withResolvers<Response>();
    const ben = { id: "ben", name: "Ben", email: "ben@example.com" };
    if (phase === "refresh") {
      queryClient.setQueryData(["user"], sam);
    }
    // Ignore abort on purpose. The obsolete response may still finish.
    fetchMock
      .mockReturnValueOnce(old.promise)
      .mockReturnValueOnce(fresh.promise);
    try {
      const navigation = load();
      const waiting = queryClient.fetchQuery(authQueryOptions());
      await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
      other.postMessage(ben.id);
      await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(2));
      expect(fetchMock.mock.calls[0]?.[1]?.signal?.aborted).toBe(true);

      fresh.resolve(Response.json({ user: ben, storedTimeZone: "UTC" }));
      expect(await navigation).toEqual({ user: ben, storedTimeZone: "UTC" });
      expect(await waiting).toMatchObject(ben);
      old.resolve(Response.json({ user: sam }));
      await new Promise((resolve) => setTimeout(resolve, 0));
      expect(queryClient.getQueryData(["user"])).toMatchObject(ben);
    } finally {
      other.close();
    }
  }
);

it("waits for the replacement 401 when another window signs out during bootstrap", async () => {
  const other = new BroadcastChannel("kamille.account");
  const old = Promise.withResolvers<Response>();
  fetchMock
    .mockReturnValueOnce(old.promise)
    .mockResolvedValueOnce(new Response(null, { status: 401 }));
  try {
    const redirect = expect(load()).rejects.toMatchObject({
      options: { to: "/", search: { redirect: href } },
    });
    await waitFor(() => expect(fetchMock).toHaveBeenCalledTimes(1));
    other.postMessage(null);
    await redirect;
    old.resolve(Response.json({ user: sam }));
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(queryClient.getQueryData(["user"])).toBeNull();
  } finally {
    other.close();
  }
});

it("rechecks the loader's account on focus and cross-tab invalidation", async () => {
  fetchMock.mockResolvedValueOnce(Response.json({ user: sam }));
  await load();
  const observer = new QueryObserver(queryClient, {
    ...authQueryOptions(),
    retry: false,
  });
  queryClient.mount();
  const unsubscribe = observer.subscribe(() => {});
  try {
    expect(fetchMock).toHaveBeenCalledTimes(1);
    const ben = { id: "ben", name: "Ben", email: "ben@example.com" };
    fetchMock.mockResolvedValueOnce(Response.json({ user: ben }));
    focusManager.setFocused(false);
    focusManager.setFocused(true);
    await waitFor(() =>
      expect(observer.getCurrentResult().data).toMatchObject(ben)
    );
    fetchMock.mockResolvedValueOnce(
      Response.json({ user: null }, { status: 401 })
    );
    await queryClient.invalidateQueries({ queryKey: ["user"] });
    expect(observer.getCurrentResult().data).toBeNull();
  } finally {
    unsubscribe();
    queryClient.unmount();
    focusManager.setFocused(undefined);
  }
});

it("checks the cookie without repeating the time-zone read once synced", async () => {
  queryClient.setQueryData(["user"], sam);
  zoneChecked.mockReturnValue(true);
  fetchMock.mockResolvedValueOnce(Response.json({ user: sam }));
  expect(await load()).toEqual({ user: sam, storedTimeZone: undefined });
  expect(fetchMock).toHaveBeenCalledWith(
    "/api/dashboard/bootstrap?timeZone=0",
    expect.anything()
  );
});

it("redirects only a signed-out visitor, preserving the dashboard address", async () => {
  queryClient.setQueryData(["user"], sam);
  fetchMock.mockResolvedValueOnce(
    Response.json({ user: null }, { status: 401 })
  );
  await expect(load()).rejects.toMatchObject({
    options: { to: "/", search: { redirect: href } },
  });
  expect(queryClient.getQueryData(["user"])).toBeNull();
});

it("never admits a cached account or redirects on a failed or malformed lookup", async () => {
  queryClient.setQueryData(["user"], sam);
  fetchMock
    .mockResolvedValueOnce(new Response("secret", { status: 503 }))
    .mockResolvedValueOnce(
      Response.json(
        { error: "Kamille is busy." },
        { status: 503, headers: { "Retry-After": "5" } }
      )
    )
    .mockResolvedValueOnce(Response.json({ user: {} }))
    .mockResolvedValueOnce(new Response("<html>"));
  for (let i = 0; i < 4; i++) {
    await expect(load()).rejects.toThrow("Could not check your session");
    expect(queryClient.getQueryData(["user"])).toEqual(sam);
  }
});

it("hands off the bootstrap channel once and closes abandoned listeners on removal", async () => {
  const close = vi.spyOn(BroadcastChannel.prototype, "close");
  try {
    fetchMock.mockResolvedValueOnce(Response.json({ user: sam }));
    await load();
    expect(close).not.toHaveBeenCalled();
    const stop = watchAccount(queryClient, sam.id);
    expect(close).not.toHaveBeenCalled();
    stop?.();
    expect(close).toHaveBeenCalledTimes(1);
    queryClient.clear();
    expect(close).toHaveBeenCalledTimes(1);

    fetchMock.mockResolvedValueOnce(Response.json({ user: sam }));
    await load();
    expect(close).toHaveBeenCalledTimes(1);
    queryClient.removeQueries({ queryKey: ["user"] });
    expect(close).toHaveBeenCalledTimes(2);
  } finally {
    close.mockRestore();
  }
});
