import {
  CancelledError,
  MutationObserver,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useChangeWeeklyGoals } from "@/components/goals/api";
import { weeklyGoals } from "@/components/goals/goals-fixture";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import { resetRemovedMutationObservers } from "./account-mutations";
import { forgetOtherAccount, leaveSignedOutAccount } from "./account-switch";
import { AuthProvider } from "./use-auth";

const router = {
  clearCache: vi.fn(),
  invalidate: vi.fn(async () => {}),
  navigate: vi.fn(async () => {}),
};
vi.mock("@tanstack/react-router", () => ({ useRouter: () => router }));
vi.mock("./queries", () => ({
  authQueryOptions: () => ({ queryKey: ["user"], enabled: false }),
}));

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.clearAllMocks();
});

it("ignores a late goal save even if the hook stays mounted and renders again", async () => {
  const client = new QueryClient();
  const key = ["weekly-goals", readBrowserTimeZone()];
  client.setQueryData(["user"], { id: "sam" });
  client.setQueryData(key, weeklyGoals());
  const request = Promise.withResolvers<Response>();
  const save = vi.fn(() => request.promise);
  vi.stubGlobal("fetch", save);
  const { result, rerender } = renderHook(useChangeWeeklyGoals, {
    wrapper: ({ children }) => (
      <QueryClientProvider client={client}>
        <AuthProvider>{children}</AuthProvider>
      </QueryClientProvider>
    ),
  });
  const onSuccess = vi.fn();
  const pending = result.current.mutateAsync(
    { goal: "food", target: 4 },
    { onSuccess }
  );
  await waitFor(() => expect(save).toHaveBeenCalledOnce());

  act(() => {
    client.setQueryData(["user"], { id: "alex" });
  });
  await waitFor(() => expect(router.invalidate).toHaveBeenCalled());
  const alex = weeklyGoals({ targets: { food: 2 } });
  client.setQueryData(key, alex);
  rerender();
  await act(async () => {
    request.resolve(Response.json(weeklyGoals({ targets: { food: 4 } })));
    await pending;
  });
  expect(client.getQueryData(key)).toEqual(alex);
  expect(onSuccess).not.toHaveBeenCalled();
  expect(result.current.isIdle).toBe(true);

  const updated = weeklyGoals({ targets: { food: 3 } });
  save.mockResolvedValueOnce(Response.json(updated));
  await act(async () => {
    await result.current.mutateAsync({ goal: "food", target: 3 });
  });
  expect(client.getQueryData(key)).toEqual(updated);
});

it.each(["sign-out", "switch"])(
  "does not restore an old feed snapshot on a late failure after %s",
  async (boundary) => {
    const client = new QueryClient();
    const key = ["feed"];
    client.setQueryData(key, "Sam's feed");
    const request = Promise.withResolvers<never>();
    const send = vi.fn(() => request.promise);
    const onSettled = vi.fn();
    const like = new MutationObserver(client, {
      onMutate: () => {
        const previous = client.getQueryData(key);
        client.setQueryData(key, "Sam's optimistic like");
        return previous;
      },
      mutationFn: send,
      onError: (_error, _variables, previous) => {
        client.setQueryData(key, previous);
      },
      onSettled,
    });
    const pending = like.mutate(undefined);
    await waitFor(() => expect(send).toHaveBeenCalled());
    expect(client.getQueryData(key)).toBe("Sam's optimistic like");

    if (boundary === "sign-out") {
      await leaveSignedOutAccount(client, router);
    } else {
      await forgetOtherAccount(client, router);
      client.setQueryData(key, "Alex's feed");
    }
    request.reject(new Error("Like failed"));
    await expect(pending).rejects.toThrow("Like failed");
    expect(client.getQueryData(key)).toBe(
      boundary === "sign-out" ? undefined : "Alex's feed"
    );
    expect(onSettled).not.toHaveBeenCalled();
    expect(client.getMutationCache().getAll()).toHaveLength(0);
  }
);

it("does not start a queued write under the next account", async () => {
  const client = new QueryClient();
  const write = vi.fn(async () => {});
  const preparation = Promise.withResolvers<void>();
  const mutation = client.getMutationCache().build(client, {
    onMutate: () => preparation.promise,
    mutationFn: write,
  });
  const pending = mutation.execute(undefined);
  await forgetOtherAccount(client, router);
  preparation.resolve();
  await expect(pending).rejects.toBeInstanceOf(CancelledError);
  expect(write).not.toHaveBeenCalled();
});

it("keeps a temporarily hidden observer from reattaching old callbacks", async () => {
  const client = new QueryClient();
  const stop = resetRemovedMutationObservers(client);
  const request = Promise.withResolvers<string>();
  const send = vi.fn(() => request.promise);
  const onSuccess = vi.fn();
  const observer = new MutationObserver(client, { mutationFn: send });
  const hide = observer.subscribe(() => {});
  const pending = observer.mutate(undefined, { onSuccess });
  await waitFor(() => expect(send).toHaveBeenCalled());
  hide();
  await forgetOtherAccount(client, router);
  const unsubscribe = observer.subscribe(() => {});
  observer.setOptions({ mutationFn: send, onSuccess });
  request.resolve("Sam's answer");
  await pending;
  expect(onSuccess).not.toHaveBeenCalled();
  expect(observer.getCurrentResult().isIdle).toBe(true);
  unsubscribe();
  stop();
});
