import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { toast } from "sonner";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CommentsPanel } from "./CommentsPanel";

const ME = "me";
let listDown = false;
let addDown = false;
/** The comment is posted, but the connection drops before the answer. */
let addLost = false;
let stored: { id: string; body: string }[] = [];

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

function shown(comment: { id: string; body: string }) {
  return {
    ...comment,
    userId: ME,
    likesCount: 0,
    createdAt: "2026-12-10T00:00:00.000Z",
    authorName: "Ada",
    authorImage: null,
    didUserLike: false,
  };
}

beforeEach(() => {
  listDown = false;
  addDown = false;
  addLost = false;
  stored = [{ id: "c1", body: "Nice pace" }];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (_input: RequestInfo | URL, init?: RequestInit) => {
      if (init?.method === "POST") {
        if (addDown) {
          return json({ error: "Comments are closed" }, 503);
        }
        const { body } = JSON.parse(String(init.body)) as { body: string };
        const added = { id: "c2", body };
        stored = [added, ...stored];
        if (addLost) {
          throw new TypeError("Failed to fetch");
        }
        return json({ comment: shown(added), commentsCount: stored.length });
      }
      return listDown
        ? json({ error: "down" }, 503)
        : json({ comments: stored.map(shown) });
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function renderPanel() {
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <CommentsPanel
        currentUserId={ME}
        target={{ type: "activity", id: "run" }}
      />
    </QueryClientProvider>
  );
}

function post(text: string) {
  fireEvent.change(screen.getByRole("textbox"), { target: { value: text } });
  fireEvent.click(screen.getByRole("button", { name: "Comment" }));
}

async function listAnswered(times: number) {
  await waitFor(() =>
    expect(
      vi.mocked(fetch).mock.calls.filter(([, init]) => init?.method !== "POST")
        .length
    ).toBeGreaterThanOrEqual(times)
  );
}

describe("CommentsPanel", () => {
  it("does not keep a refused comment when the comments had not loaded", async () => {
    const said = vi.spyOn(toast, "error");
    listDown = true;
    addDown = true;
    renderPanel();
    await listAnswered(1);
    await waitFor(() =>
      expect(screen.queryByText("Loading comments...")).toBeNull()
    );
    post("Well done");
    await waitFor(() =>
      expect(said).toHaveBeenCalledWith("Comments are closed")
    );
    await listAnswered(2);
    // Still in the box to send again, and nowhere else.
    expect(screen.getAllByText("Well done")).toHaveLength(1);
    expect(screen.getByRole("textbox")).toHaveProperty("value", "Well done");
  });

  it("does not show a posted comment as the only one when the others had not loaded", async () => {
    const said = vi.spyOn(toast, "success");
    listDown = true;
    renderPanel();
    await listAnswered(1);
    post("Well done");
    await waitFor(() => expect(said).toHaveBeenCalledWith("Comment added"));
    await listAnswered(2);
    expect(screen.queryByText("Well done")).toBeNull();
  });

  it("puts the list back when a comment is refused", async () => {
    const said = vi.spyOn(toast, "error");
    addDown = true;
    renderPanel();
    await screen.findByText("Nice pace");
    post("Well done");
    await waitFor(() =>
      expect(said).toHaveBeenCalledWith("Comments are closed")
    );
    expect(screen.getAllByText("Well done")).toHaveLength(1);
    expect(screen.getByText("Nice pace")).toBeTruthy();
  });

  it("shows a comment that was posted though no answer came back", async () => {
    const said = vi.spyOn(toast, "error");
    addLost = true;
    renderPanel();
    await screen.findByText("Nice pace");
    post("Well done");
    await waitFor(() =>
      expect(said).toHaveBeenCalledWith(
        "Couldn't tell whether your comment was posted: the connection dropped. Check the comments before you post it again."
      )
    );
    // In the box and, read again, in the list.
    await waitFor(() =>
      expect(screen.getAllByText("Well done")).toHaveLength(2)
    );
  });

  it("does not say that there are no comments when they did not load", async () => {
    listDown = true;
    renderPanel();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn't load the comments."
    );
    expect(screen.queryByText("No comments yet.")).toBeNull();
    listDown = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByText("Nice pace")).toBeTruthy();
  });
});
