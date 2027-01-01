import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { TaskComment, TaskCommentList } from "@/lib/tasks/types";
import { CommentCount } from "../TaskTree";
import { commentTime, TaskComments } from "./TaskComments";

const TODAY = "2026-12-16";

function comment(overrides: Partial<TaskComment>): TaskComment {
  return {
    id: "c1",
    content: "Felt good",
    postedAt: "2026-12-16T14:00:00.000Z",
    mine: true,
    attachment: null,
    ...overrides,
  };
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

let list: TaskCommentList;
let failures = 0;
let failsWith = 502;
/** Todoist makes the comment although the answer is a failure. */
let answerIsLost = false;
let made = 0;
const requests: { method: string; url: string; body: unknown }[] = [];

function save(content: string) {
  made += 1;
  const added = comment({ id: `made-${made}`, content });
  list = { ...list, comments: [...list.comments, added] };
  return added;
}

beforeEach(() => {
  requests.length = 0;
  failures = 0;
  failsWith = 502;
  answerIsLost = false;
  list = {
    todoist: "ready",
    notice: null,
    comments: [
      comment({}),
      comment({
        id: "c2",
        content: "Nice **streak**",
        mine: false,
        attachment: {
          resourceType: "file",
          name: "route.gpx",
          url: "https://files.todoist.com/route.gpx",
        },
      }),
    ],
  };
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      const method = init?.method ?? "GET";
      const body = init?.body ? JSON.parse(String(init.body)) : null;
      requests.push({ method, url, body });
      if (url === "/api/tasks/films/comments") {
        return method === "GET"
          ? json({ ...list, comments: [] })
          : json({ comment: comment({ content: body.content }) }, 201);
      }
      if (url === "/api/tasks/books/comments" && method === "GET") {
        return json(list);
      }
      if (url === "/api/tasks/books/comments" && method === "POST") {
        if (failures > 0) {
          failures -= 1;
          if (answerIsLost) {
            save(body.content);
          }
          return json({ error: "Todoist didn't save it." }, failsWith);
        }
        const added = save(body.content);
        return json({ comment: added }, 201);
      }
      if (url.startsWith("/api/tasks?")) {
        return json({ tasks: [] });
      }
      return json({ error: "Not found" }, 404);
    })
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function renderComments() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return {
    client,
    ...render(
      <QueryClientProvider client={client}>
        <TaskComments taskId="books" today={TODAY} />
      </QueryClientProvider>
    ),
  };
}

describe("TaskComments", () => {
  it("lists the task's comments with a menu only on the user's own", async () => {
    renderComments();
    const rows = await screen.findAllByTestId("task-comment");
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText("Felt good")).toBeTruthy();
    expect(
      within(rows[0]!).getByRole("button", { name: "Comment actions" })
    ).toBeTruthy();
    expect(
      within(rows[1]!).queryByRole("button", { name: "Comment actions" })
    ).toBeNull();
    expect(within(rows[1]!).getByText("streak").tagName).toBe("STRONG");
    const file = within(rows[1]!).getByRole("link", { name: /route\.gpx/ });
    expect(file.getAttribute("href")).toBe(
      "https://files.todoist.com/route.gpx"
    );
    expect(file.getAttribute("rel")).toContain("noopener");
  });

  it("adds a comment", async () => {
    renderComments();
    const box = await screen.findByRole("textbox", { name: "Add a comment" });
    fireEvent.focus(box);
    fireEvent.change(box, { target: { value: "  Ran 5k  " } });
    fireEvent.click(screen.getByRole("button", { name: "Comment" }));
    await waitFor(() =>
      expect(screen.getAllByTestId("task-comment")).toHaveLength(3)
    );
    expect(requests.find((r) => r.method === "POST")?.body).toEqual({
      content: "Ran 5k",
      clientRequestId: expect.any(String),
    });
    expect((box as HTMLTextAreaElement).value).toBe("");
  });

  it("sends the same id for the same comment until it is saved", async () => {
    failures = 3;
    renderComments();
    const box = await screen.findByRole("textbox", { name: "Add a comment" });
    fireEvent.focus(box);
    const posts = () =>
      requests
        .filter((r) => r.method === "POST")
        .map((r) => r.body as { content: string; clientRequestId: string });
    const press = async (content: string) => {
      const before = posts().length;
      await waitFor(() => expect(box).toBeEnabled());
      fireEvent.focus(box);
      fireEvent.change(box, { target: { value: content } });
      fireEvent.click(screen.getByRole("button", { name: "Comment" }));
      await waitFor(() => expect(posts()).toHaveLength(before + 1));
    };
    for (const content of ["Ran 5k", "Ran 5k", "Ran 6k", "Ran 6k", "Ran 6k"]) {
      await press(content);
    }
    const [first, again, changed, saved, another] = posts().map(
      (post) => post.clientRequestId
    );
    expect(again).toBe(first);
    expect(changed).not.toBe(first);
    expect(saved).toBe(changed);
    expect(another).not.toBe(saved);
  });

  describe("after an answer that never came", () => {
    const box = () =>
      screen.findByRole<HTMLTextAreaElement>("textbox", {
        name: "Add a comment",
      });
    const sentIds = () =>
      requests
        .filter((r) => r.method === "POST")
        .map((r) => (r.body as { clientRequestId: string }).clientRequestId);
    const press = async (content: string) => {
      const before = sentIds().length;
      const field = await box();
      await waitFor(() => expect(field).toBeEnabled());
      fireEvent.focus(field);
      fireEvent.change(field, { target: { value: content } });
      fireEvent.click(screen.getByRole("button", { name: "Comment" }));
      await waitFor(() => expect(sentIds()).toHaveLength(before + 1));
      await waitFor(async () => expect(await box()).toBeEnabled());
    };
    beforeEach(() => {
      failures = 1;
    });

    it("sends another id for the same text on another task", async () => {
      const { rerender, client } = renderComments();
      await press("Done");
      rerender(
        <QueryClientProvider client={client}>
          <TaskComments taskId="films" today={TODAY} />
        </QueryClientProvider>
      );
      await press("Done");
      const [onBooks, onFilms] = sentIds();
      expect(onFilms).not.toBe(onBooks);
    });

    it("forgets the id on Cancel", async () => {
      renderComments();
      await press("Done");
      fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      await press("Done");
      const [first, second] = sentIds();
      expect(second).not.toBe(first);
    });

    it("forgets the id when Todoist no longer has the comment", async () => {
      failures = 2;
      failsWith = 404;
      renderComments();
      await press("Done");
      // Todoist can also fail to find a comment that it has only just made.
      await press("Done");
      await press("Done");
      const [first, second, third] = sentIds();
      expect(second).toBe(first);
      expect(third).not.toBe(first);
    });

    it("takes the comment for saved once the list shows it", async () => {
      answerIsLost = true;
      const { client } = renderComments();
      // The same text from before is not the one that was just sent.
      await press("Felt good");
      await client.refetchQueries({ queryKey: ["task-comments"] });
      await waitFor(async () => expect((await box()).value).toBe(""));
      await press("Felt good");
      const [first, second] = sentIds();
      expect(second).not.toBe(first);
    });

    it("keeps what was typed since when the list shows the comment", async () => {
      answerIsLost = true;
      const { client } = renderComments();
      await press("Done");
      fireEvent.change(await box(), { target: { value: "Done, and more" } });
      await client.refetchQueries({ queryKey: ["task-comments"] });
      await waitFor(() =>
        expect(screen.getAllByTestId("task-comment")).toHaveLength(3)
      );
      expect((await box()).value).toBe("Done, and more");
    });
  });

  it("stays hidden when Todoist isn't connected", async () => {
    list = { todoist: "not_connected", notice: null, comments: [] };
    const { container } = renderComments();
    await waitFor(() => expect(requests).toHaveLength(1));
    expect(container.textContent).toBe("");
  });

  it("explains why a task that isn't in Todoist yet can't take comments", async () => {
    list = { todoist: "not_synced", notice: null, comments: [] };
    renderComments();
    expect(
      await screen.findByText("You can comment once this task reaches Todoist.")
    ).toBeTruthy();
    expect(screen.queryByRole("textbox")).toBeNull();
  });
});

describe("comment helpers", () => {
  it("counts comments on a row, and shows nothing without any", () => {
    const { rerender, container } = render(<CommentCount count={3} />);
    expect(screen.getByTestId("comment-count").textContent).toContain("3");
    rerender(<CommentCount count={0} />);
    expect(container.textContent).toBe("");
  });

  it("says when a comment was posted", () => {
    // In the browser's time zone, as the answer is.
    const posted = (day: string) => new Date(`${day}T14:05:00`).toISOString();
    expect(commentTime(posted("2026-12-16"), TODAY)).toMatch(/^Today/);
    expect(commentTime(posted("2026-12-15"), TODAY)).toMatch(/^Yesterday/);
    expect(commentTime(posted("2025-03-02"), TODAY)).toContain("2025");
  });
});
