import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import type { ReactNode } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PostMenu } from "@/components/feed/PostMenu";
import { BlockedPeople } from "@/components/social/BlockedPeople";
import { PersonMenu } from "@/components/social/PersonMenu";

vi.mock("sonner", () => ({
  toast: { success: vi.fn(), error: vi.fn() },
}));

// The switch measures itself, which jsdom can't.
globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

const fetchMock = vi.fn();

const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });

function show(children: ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return render(
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
}

/** What was sent to the server: method, address and body. */
const sent = () =>
  fetchMock.mock.calls
    .filter(([, init]) => init?.method)
    .map(([url, init]) => [init.method, url, JSON.parse(init.body)]);

async function choose(item: string) {
  fireEvent.keyDown(screen.getByRole("button", { name: /^More about/ }), {
    key: "Enter",
  });
  fireEvent.click(await screen.findByRole("menuitem", { name: item }));
}

beforeEach(() => {
  vi.clearAllMocks();
  fetchMock.mockReset();
  vi.stubGlobal("fetch", fetchMock);
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const TARGET = {
  type: "comment",
  postId: "workout:w",
  commentId: "c",
} as const;

describe("PersonMenu", () => {
  it("asks before it blocks, and then leaves", async () => {
    fetchMock.mockImplementation(async () => json({ isBlocked: true }));
    const onBlocked = vi.fn();
    show(
      <PersonMenu
        displayName="Alex Kim"
        onBlocked={onBlocked}
        target={{ type: "person", userId: "alex" }}
        userId="alex"
      />
    );
    await choose("Block Alex Kim…");
    expect(await screen.findByText("Block Alex Kim?")).toBeInTheDocument();
    expect(fetchMock).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Block" }));
    await waitFor(() => expect(onBlocked).toHaveBeenCalledOnce());
    expect(sent()).toEqual([
      ["POST", "/api/social/blocks", { userId: "alex" }],
    ]);
  });

  it("stays when blocking fails", async () => {
    fetchMock.mockImplementation(async () => json({ error: "No" }, 500));
    const onBlocked = vi.fn();
    show(
      <PersonMenu
        displayName="Alex Kim"
        onBlocked={onBlocked}
        target={TARGET}
        userId="alex"
      />
    );
    await choose("Block Alex Kim…");
    fireEvent.click(await screen.findByRole("button", { name: "Block" }));
    expect(
      await screen.findByText("Couldn't block this person")
    ).toBeInTheDocument();
    expect(onBlocked).not.toHaveBeenCalled();
  });

  it("reports with a reason, and blocks unless told not to", async () => {
    fetchMock.mockImplementation(async () => json({ alreadyReported: false }));
    const onBlocked = vi.fn();
    show(
      <PersonMenu
        displayName="Alex Kim"
        onBlocked={onBlocked}
        target={TARGET}
        userId="alex"
      />
    );
    await choose("Report comment…");
    // True for everyone, also when the person reported is an admin.
    expect(
      screen.getByText(
        "An admin will look at it. Kamille's admins can see who sent a report. Nobody else is told."
      )
    ).toBeInTheDocument();
    const submit = await screen.findByRole("button", { name: "Send report" });
    expect(submit).toBeDisabled();
    expect(
      screen.getByRole("switch", { name: "Also block Alex Kim" })
    ).toBeChecked();
    fireEvent.click(screen.getByRole("radio", { name: "Harassment or hate" }));
    fireEvent.change(screen.getByLabelText("Anything to add? (optional)"), {
      target: { value: " Again. " },
    });
    fireEvent.click(submit);
    await waitFor(() => expect(onBlocked).toHaveBeenCalledOnce());
    expect(sent()).toEqual([
      [
        "POST",
        "/api/social/reports",
        {
          target: TARGET,
          reason: "harassment",
          note: "Again.",
          alsoBlock: true,
        },
      ],
    ]);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("says that it was already reported", async () => {
    fetchMock.mockImplementation(async () => json({ alreadyReported: true }));
    const onBlocked = vi.fn();
    show(
      <PersonMenu
        displayName="Alex Kim"
        onBlocked={onBlocked}
        target={TARGET}
        userId="alex"
      />
    );
    await choose("Report comment…");
    fireEvent.click(await screen.findByRole("radio", { name: "Spam" }));
    fireEvent.click(screen.getByRole("switch"));
    fireEvent.click(screen.getByRole("button", { name: "Send report" }));
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        "You already reported this",
        undefined
      )
    );
    expect(sent()[0]![2]).toMatchObject({ alsoBlock: false, note: null });
    expect(onBlocked).not.toHaveBeenCalled();
  });

  it("keeps what was written when sending fails", async () => {
    fetchMock.mockImplementation(async () =>
      json({ error: "Too many reports. Try again later." }, 429)
    );
    show(<PersonMenu displayName="Alex Kim" target={TARGET} userId="alex" />);
    await choose("Report comment…");
    fireEvent.click(await screen.findByRole("radio", { name: "Spam" }));
    const note = screen.getByLabelText("Anything to add? (optional)");
    fireEvent.change(note, { target: { value: "Again" } });
    fireEvent.click(screen.getByRole("button", { name: "Send report" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Too many reports. Try again later."
    );
    expect(note).toHaveValue("Again");
    expect(screen.getByRole("button", { name: "Send report" })).toBeEnabled();
  });
});

describe("PostMenu", () => {
  const target = { kind: "activity", activityId: "w" } as never;

  it("is not on one's own post, nor for someone signed out", () => {
    for (const viewerId of ["alex", undefined]) {
      const { container } = show(
        <PostMenu
          authorId="alex"
          authorName="Alex Kim"
          target={target}
          viewerId={viewerId}
        />
      );
      expect(container).toBeEmptyDOMElement();
      cleanup();
    }
  });
});

describe("BlockedPeople", () => {
  const kim = {
    userId: "kim",
    username: "kimberg",
    displayName: "Kim Berg",
    avatarUrl: null,
    blockedAt: "2026-12-22T09:00:00.000Z",
  };

  it("unblocks, and says when nobody is left", async () => {
    let people = [kim];
    fetchMock.mockImplementation(async (_url, init) => {
      if (init?.method === "DELETE") {
        people = [];
        return json({ isBlocked: false });
      }
      return json({ people, nextCursor: null });
    });
    show(<BlockedPeople />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Unblock Kim Berg" })
    );
    expect(
      await screen.findByText("You haven't blocked anyone")
    ).toBeInTheDocument();
    expect(sent()).toEqual([
      ["DELETE", "/api/social/blocks", { userId: "kim" }],
    ]);
  });

  it("does not say that nobody is blocked when it could not load", async () => {
    fetchMock.mockImplementation(async () => json({}, 500));
    show(<BlockedPeople />);
    expect(await screen.findByText(/Couldn't load/)).toBeInTheDocument();
    expect(screen.queryByText("You haven't blocked anyone")).toBeNull();
  });
});
