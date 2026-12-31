import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { DeleteAccountCard, type DeletionInfo } from "./DeleteAccountCard";

const requestPasswordReset = vi.hoisted(() =>
  vi.fn(async () => ({ error: null }))
);
vi.mock("@/lib/auth/auth-client", () => ({
  default: { requestPasswordReset },
}));

const passwordAccount: DeletionInfo = {
  username: "kim",
  confirmText: "kim",
  proof: "password",
  recentSignIn: false,
  recentSignInUntil: "2026-12-16T12:15:00.000Z",
  providers: [],
  lastAdmin: false,
};

function stubApi(
  info: DeletionInfo,
  answer: { status: number; body: unknown } = {
    status: 200,
    body: { deleted: true },
  }
) {
  const posts: unknown[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_url: string, init?: RequestInit) => {
      if (init?.method === "POST") {
        posts.push(JSON.parse(String(init.body)));
        // The session is gone before the page hears that the deletion worked.
        if (answer.status === 200) client.setQueryData(["user"], null);
        return Response.json(answer.body, { status: answer.status });
      }
      return Response.json(info);
    })
  );
  return posts;
}

let client: QueryClient;
async function openDialog() {
  client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  client.setQueryData(["user"], { id: "kim-id" });
  render(
    <QueryClientProvider client={client}>
      <DeleteAccountCard email="kim@example.com" />
    </QueryClientProvider>
  );
  fireEvent.click(screen.getByRole("button", { name: "Delete account" }));
  return screen.findByRole("dialog", { name: "Delete your account?" });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  requestPasswordReset.mockClear();
});

describe("DeleteAccountCard", () => {
  it("asks a password account for its username and password", async () => {
    const posts = stubApi(passwordAccount, {
      status: 403,
      body: { error: "That password is not right.", code: "wrong_password" },
    });
    const dialog = await openDialog();
    expect(dialog).toHaveTextContent("cannot be undone");
    expect(dialog).toHaveTextContent("What is deleted");
    expect(dialog).toHaveTextContent("What stays");
    expect(dialog).toHaveTextContent("this server’s administrator");
    expect(dialog).not.toHaveTextContent("within an hour");
    expect(dialog).not.toHaveTextContent("we send one email");
    const submit = await screen.findByRole("button", {
      name: "Delete my account",
    });
    expect(submit).toBeDisabled();

    fireEvent.change(screen.getByLabelText(/Type your username/), {
      target: { value: "kim" },
    });
    expect(submit).toBeDisabled();
    fireEvent.change(screen.getByLabelText("Your password"), {
      target: { value: "nope" },
    });
    expect(submit).toBeEnabled();
    fireEvent.click(submit);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "That password is not right."
    );
    // No user id is ever sent: the server deletes the session's account.
    expect(posts).toEqual([{ confirmUsername: "kim", password: "nope" }]);
  });

  it("keeps hosted deletion guidance on the hosted service", async () => {
    vi.stubGlobal("location", new URL("https://kamille.app"));
    stubApi(passwordAccount);
    const dialog = await openDialog();
    expect(dialog).toHaveTextContent("within an hour");
    expect(dialog).toHaveTextContent("we send one email");
    expect(dialog).not.toHaveTextContent("this server’s administrator");
  });

  it("keeps deletion locked and offers email recovery for an old provider session", async () => {
    stubApi({
      ...passwordAccount,
      proof: "recent_sign_in",
      providers: ["google"],
    });
    await openDialog();
    const again = await screen.findByRole("button", {
      name: "Email me a password link",
    });
    expect(screen.queryByLabelText("Your password")).toBeNull();
    fireEvent.change(screen.getByLabelText(/Type your username/), {
      target: { value: "kim" },
    });
    expect(
      screen.getByRole("button", { name: "Delete my account" })
    ).toBeDisabled();
    expect(screen.queryByRole("button", { name: /Google|Apple/ })).toBeNull();
    fireEvent.click(again);
    await waitFor(() =>
      expect(requestPasswordReset).toHaveBeenCalledWith({
        email: "kim@example.com",
        redirectTo: window.location.origin + "/reset-password",
      })
    );
    expect(
      screen.getByRole("button", { name: "Delete my account" })
    ).toBeDisabled();
  });

  it("lets a recently signed-in Google account confirm with the username", async () => {
    const posts = stubApi({
      ...passwordAccount,
      proof: "recent_sign_in",
      recentSignIn: true,
      providers: ["google"],
    });
    const assign = vi.fn();
    vi.stubGlobal("location", { ...window.location, assign });
    const copy = (name: string, userId: string) =>
      localStorage.setItem(
        `kamille.live-workout.v1:${name}`,
        JSON.stringify({ userId, dirty: true })
      );
    localStorage.clear();
    copy("own", "kim-id");
    copy("other", "alex-id");
    await openDialog();
    fireEvent.change(await screen.findByLabelText(/Type your username/), {
      target: { value: "@Kim" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Delete my account" }));
    await waitFor(() =>
      expect(assign).toHaveBeenCalledWith("/?accountDeleted=1")
    );
    expect(posts).toEqual([{ confirmUsername: "@Kim" }]);
    // Nothing of the account stays here, not even what it had not sent.
    expect(Object.keys(localStorage)).toEqual([
      "kamille.live-workout.v1:other",
    ]);
    localStorage.clear();
  });

  it("tells the last administrator why it cannot be deleted", async () => {
    stubApi({ ...passwordAccount, lastAdmin: true });
    await openDialog();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "only administrator"
    );
    expect(
      screen.queryByRole("button", { name: "Delete my account" })
    ).toBeNull();
  });
});
