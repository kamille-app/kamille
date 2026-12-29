import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type {
  FeedBookUpdate,
  FeedUpdateView,
  FeedWatchUpdate,
} from "@/lib/feed/media-updates";
import { goodreadsRichText } from "@/lib/reading/goodreads-csv";
import { MediaUpdateRow, updateAnchor, updateVerb } from "./MediaUpdateRow";

vi.mock("@tanstack/react-router", () => ({
  Link: ({
    children,
    className,
    to,
    search,
  }: {
    children: ReactNode;
    className?: string;
    to: string;
    search?: Record<string, string>;
  }) => (
    <a
      className={className}
      href={`${to}?${new URLSearchParams(search ?? {}).toString()}`}
    >
      {children}
    </a>
  ),
}));

vi.mock("@/components/AvatarImage", () => ({
  AvatarImageComponent: ({ name }: { name: string | null }) => (
    <span>{name?.slice(0, 1)}</span>
  ),
}));

afterEach(cleanup);

const author = {
  userId: "maya",
  authorName: "Maya Ortiz",
  authorUsername: "maya",
  authorAvatarUrl: null,
  likesCount: 0,
  commentsCount: 0,
  didUserLike: false,
};

/** Reaction props for rows whose like and comment buttons aren't under test. */
const reactions = {
  canInteract: true,
  likePending: false,
  commentsOpen: false,
  onLike: () => undefined,
  onToggleComments: () => undefined,
};

const finished: FeedBookUpdate & typeof author = {
  ...author,
  type: "book",
  event: "finished",
  id: "book:s1:finished",
  day: "2026-12-14",
  sortAt: "2026-12-14T20:00:00.000Z",
  entryId: "11111111-1111-4111-8111-111111111111",
  shelf: "read",
  title: "Piranesi",
  authors: "Susanna Clarke",
  coverUrl: "https://covers.example/piranesi.jpg",
  rating: 4.5,
  review: "The house is a wonder.",
  reviewHasSpoilers: false,
};

const film: FeedWatchUpdate & typeof author = {
  ...author,
  userId: "me",
  authorName: "Cameron",
  authorUsername: "cameron",
  type: "watch",
  event: "logged",
  id: "watch-log:l1",
  day: "2026-12-14",
  sortAt: "2026-12-14T22:00:00.000Z",
  entryId: "22222222-2222-4222-8222-222222222222",
  kind: "movie",
  section: "diary",
  title: "Perfect Days",
  year: 2023,
  posterUrl: null,
  rating: 5,
  liked: true,
  rewatch: false,
  review: null,
  seasonNumber: null,
  episodeCount: 0,
  episodeLabel: null,
};

describe("updateVerb", () => {
  it("says what happened", () => {
    expect(updateVerb(finished)).toBe("Finished reading");
    expect(updateVerb({ ...finished, event: "started" })).toBe(
      "Started reading"
    );
    expect(updateVerb(film)).toBe("Watched");
    expect(updateVerb({ ...film, rewatch: true })).toBe("Rewatched");
    expect(updateVerb({ ...film, kind: "tv", seasonNumber: 2 })).toBe(
      "Watched season 2"
    );
    expect(
      updateVerb({ ...film, kind: "tv", event: "episodes", episodeCount: 1 })
    ).toBe("Watched an episode");
    expect(
      updateVerb({ ...film, kind: "tv", event: "episodes", episodeCount: 6 })
    ).toBe("Watched 6 episodes");
  });
});

describe("MediaUpdateRow", () => {
  it("shows someone else's finished book with its rating and review, unlinked", () => {
    render(<MediaUpdateRow {...reactions} isOwn={false} update={finished} />);
    const row = screen.getByTestId("feed-update");
    expect(row).toHaveAttribute("data-update", "book-finished");
    expect(screen.getByText("· Finished reading")).toBeInTheDocument();
    expect(screen.getByRole("heading", { name: "Piranesi" })).toBeVisible();
    expect(screen.getByText("Susanna Clarke")).toBeInTheDocument();
    expect(screen.getByLabelText("4.5 out of 5 stars")).toBeInTheDocument();
    expect(screen.getByText("The house is a wonder.")).toBeInTheDocument();
    expect(screen.getByText("Book")).toBeInTheDocument();
    // Only the author link: nobody else's shelf opens from the Feed.
    expect(
      [...row.querySelectorAll("a")].map((a) => a.getAttribute("href"))
    ).not.toContainEqual(expect.stringContaining("/dashboard/books"));
  });

  it("links the viewer's own film to its diary entry", () => {
    render(<MediaUpdateRow {...reactions} isOwn update={film} />);
    const link = screen.getByRole("link", { name: "Perfect Days" });
    expect(link.getAttribute("href")).toContain("/dashboard/movies?");
    expect(link.getAttribute("href")).toContain(`entry=${film.entryId}`);
    expect(link.getAttribute("href")).toContain("section=diary");
    expect(screen.getByLabelText("Liked")).toBeInTheDocument();
    expect(screen.getByText("2023")).toBeInTheDocument();
    expect(screen.getByText("Film")).toBeInTheDocument();
  });

  it("names the episodes of a binge in one row", () => {
    const binge: FeedUpdateView = {
      ...film,
      kind: "tv",
      event: "episodes",
      section: "tv-watching",
      title: "Severance",
      rating: null,
      liked: false,
      episodeCount: 5,
      episodeLabel: "S2 E1–E5",
    };
    render(<MediaUpdateRow {...reactions} isOwn update={binge} />);
    expect(screen.getByText("· Watched 5 episodes")).toBeInTheDocument();
    expect(screen.getByText("S2 E1–E5")).toBeInTheDocument();
    expect(screen.getByText("TV")).toBeInTheDocument();
    expect(screen.queryByLabelText(/out of 5 stars/)).toBeNull();
  });

  it("hides a review with spoilers until asked", () => {
    render(
      <MediaUpdateRow
        {...reactions}
        isOwn={false}
        update={{ ...finished, reviewHasSpoilers: true }}
      />
    );
    expect(screen.queryByText("The house is a wonder.")).toBeNull();
    fireEvent.click(
      screen.getByRole("button", { name: "The review has spoilers. Show it" })
    );
    expect(screen.getByText("The house is a wonder.")).toBeInTheDocument();
  });

  it("shows tags in an imported review as characters", () => {
    const written =
      "<script>alert(1)</script> <img src=x onerror=alert(1)> &lt;b onclick=alert(1)&gt;";
    const review = goodreadsRichText(written);
    render(
      <MediaUpdateRow
        {...reactions}
        isOwn={false}
        update={{ ...finished, review }}
      />
    );
    const shown = screen.getByTestId("feed-review");
    expect(shown.textContent).toContain("<script>alert(1)</script>");
    expect(shown.textContent).toContain("<b onclick=alert(1)>");
    expect(shown.childElementCount).toBe(0);
  });

  it("shortens a long review behind Read more", () => {
    const review = "A slow, patient book. ".repeat(20);
    render(
      <MediaUpdateRow
        {...reactions}
        isOwn={false}
        update={{ ...finished, review }}
      />
    );
    expect(screen.getByTestId("feed-review").className).toContain(
      "line-clamp-3"
    );
    fireEvent.click(screen.getByRole("button", { name: "Read more" }));
    expect(screen.getByTestId("feed-review").className).not.toContain(
      "line-clamp-3"
    );
  });

  it("has its own like and comment buttons with counts", () => {
    const onLike = vi.fn();
    const onToggleComments = vi.fn();
    const { rerender } = render(
      <MediaUpdateRow
        {...reactions}
        comments={<p>Comments go here</p>}
        isOwn={false}
        onLike={onLike}
        onToggleComments={onToggleComments}
        update={{ ...finished, likesCount: 3, commentsCount: 2 }}
      />
    );
    const like = screen.getByRole("button", { name: /likes/ });
    expect(like).toHaveTextContent("3");
    expect(like).toHaveAttribute("aria-pressed", "false");
    const comments = screen.getByRole("button", { name: /comments/ });
    expect(comments).toHaveTextContent("2");
    expect(comments).toHaveAttribute("aria-expanded", "false");
    fireEvent.click(like);
    fireEvent.click(comments);
    expect(onLike).toHaveBeenCalledOnce();
    expect(onToggleComments).toHaveBeenCalledOnce();

    rerender(
      <MediaUpdateRow
        {...reactions}
        comments={<p>Comments go here</p>}
        commentsOpen
        isOwn={false}
        update={{ ...finished, likesCount: 4, didUserLike: true }}
      />
    );
    expect(screen.getByRole("button", { name: /likes/ })).toHaveAttribute(
      "aria-pressed",
      "true"
    );
    expect(screen.getByText("Comments go here")).toBeInTheDocument();
  });

  it("can't be liked or opened when signed out", () => {
    render(
      <MediaUpdateRow
        {...reactions}
        canInteract={false}
        isOwn={false}
        update={film}
      />
    );
    expect(screen.getByRole("button", { name: /likes/ })).toBeDisabled();
    expect(screen.getByRole("button", { name: /comments/ })).toBeDisabled();
  });

  it("carries its update id for links from notifications", () => {
    render(<MediaUpdateRow {...reactions} isOwn update={film} />);
    const row = screen.getByTestId("feed-update");
    expect(row).toHaveAttribute("data-update-key", film.id);
    expect(row.id).toBe(updateAnchor(film.id));
    expect(updateAnchor("watch-log:abc")).toBe("update-watch-log-abc");
  });
});
