import { Link } from "@tanstack/react-router";
import { BookOpen, Clapperboard, Heart, Tv } from "lucide-react";
import { useState, type ReactNode } from "react";
import { AuthorAvatar, AuthorName } from "@/components/feed/FeedAuthor";
import { GithubUpdateRow } from "@/components/feed/GithubUpdateRow";
import {
  likedAndAddedVerb,
  PlaylistUpdateRow,
  playlistVerb,
} from "@/components/feed/PlaylistUpdateRow";
import { ReactionButtons } from "@/components/feed/ReactionButtons";
import { Collapse } from "@/components/motion/Collapse";
import { Stars } from "@/components/media/Stars";
import { Badge } from "@/components/ui/badge";
import { isShelf } from "@/components/books/shelves";
import { githubWeekLabel } from "@/integrations/github/friend-view";
import type {
  FeedBookUpdate,
  FeedUpdate,
  FeedUpdateView,
  FeedWatchUpdate,
} from "@/lib/feed/media-updates";
import { cn } from "@/lib/utils";

type MediaUpdateRowProps = {
  update: FeedUpdateView;
  /** The viewer's own update: the title links to their shelf. */
  isOwn: boolean;
  canInteract: boolean;
  likePending: boolean;
  commentsOpen: boolean;
  onLike: () => void;
  onToggleComments: () => void;
  comments?: ReactNode;
  /** Report and block, for someone else's post. */
  menu?: ReactNode;
};

/** Element id for an update's row, so a notification can scroll to it. */
export function updateAnchor(updateKey: string): string {
  return `update-${updateKey.replace(/[^a-z0-9-]/gi, "-")}`;
}

/** What happened, as the Feed says it after the person's name. */
export function updateVerb(update: FeedUpdate): string {
  if (update.type === "playlist") {
    if (update.playlist.id === "liked-songs") {
      return update.songCount === 1
        ? "Liked a song"
        : `Liked ${update.songCount} songs`;
    }
    const verb =
      update.likedUntil == null
        ? playlistVerb(update.songCount)
        : likedAndAddedVerb(update.songCount);
    return `${verb} ${update.playlist.name}`;
  }
  if (update.type === "github") {
    return githubWeekLabel(update.monday);
  }
  if (update.type === "book") {
    return update.event === "started" ? "Started reading" : "Finished reading";
  }
  if (update.event === "episodes") {
    return update.episodeCount === 1
      ? "Watched an episode"
      : `Watched ${update.episodeCount} episodes`;
  }
  const verb = update.rewatch ? "Rewatched" : "Watched";
  if (update.kind === "tv" && update.seasonNumber != null) {
    return update.seasonNumber === 0
      ? `${verb} the specials`
      : `${verb} season ${update.seasonNumber}`;
  }
  return verb;
}

type BookOrWatch = FeedBookUpdate | FeedWatchUpdate;

function kindLabel(update: BookOrWatch): { label: string; icon: ReactNode } {
  const icon = "size-3";
  if (update.type === "book") {
    return { label: "Book", icon: <BookOpen className={icon} /> };
  }
  if (update.kind === "tv") {
    return { label: "TV", icon: <Tv className={icon} /> };
  }
  return { label: "Film", icon: <Clapperboard className={icon} /> };
}

function subtitle(update: BookOrWatch): string | null {
  if (update.type === "book") {
    return update.authors || null;
  }
  if (update.event === "episodes") {
    return update.episodeLabel;
  }
  return update.year ? String(update.year) : null;
}

/** Book covers and posters share the 2:3 frame. */
function Art({ src }: { src: string | null }) {
  const frame =
    "aspect-[2/3] w-12 shrink-0 rounded-[5px] border border-border bg-muted object-cover sm:w-14";
  if (!src) {
    return <span aria-hidden="true" className={cn(frame, "block")} />;
  }
  return (
    <img
      alt=""
      className={frame}
      loading="lazy"
      referrerPolicy="no-referrer"
      src={src}
    />
  );
}

function OwnLink({
  update,
  className,
  children,
  decorative = false,
}: {
  update: FeedBookUpdate | FeedWatchUpdate;
  className?: string;
  children: ReactNode;
  /** A picture beside the title's own link: pointer only, skipped otherwise. */
  decorative?: boolean;
}) {
  const skipped = decorative
    ? ({ "aria-hidden": true, tabIndex: -1 } as const)
    : {};
  if (update.type === "book") {
    return (
      <Link
        className={className}
        search={{
          book: update.entryId,
          detail: "open",
          ...(isShelf(update.shelf) ? { shelf: update.shelf } : {}),
        }}
        to="/dashboard/books"
        {...skipped}
      >
        {children}
      </Link>
    );
  }
  return (
    <Link
      className={className}
      search={{
        detail: "open",
        entry: update.entryId,
        section: update.section,
      }}
      to="/dashboard/movies"
      {...skipped}
    >
      {children}
    </Link>
  );
}

function Review({ text, hasSpoilers }: { text: string; hasSpoilers: boolean }) {
  const [revealed, setRevealed] = useState(!hasSpoilers);
  const [expanded, setExpanded] = useState(false);
  if (!revealed) {
    return (
      <button
        className="mt-2 rounded-md border border-border border-dashed px-2.5 py-1.5 text-left text-muted-foreground text-xs hover:bg-accent"
        onClick={() => setRevealed(true)}
        type="button"
      >
        The review has spoilers. Show it
      </button>
    );
  }
  const long = text.length > 240;
  return (
    <div className="mt-2">
      <p
        className={cn(
          "whitespace-pre-line text-foreground/90 text-sm leading-relaxed",
          long && !expanded && "line-clamp-3"
        )}
        data-testid="feed-review"
      >
        {text}
      </p>
      {long ? (
        <button
          aria-expanded={expanded}
          className="mt-1 text-muted-foreground text-xs hover:text-foreground hover:underline"
          onClick={() => setExpanded((value) => !value)}
          type="button"
        >
          {expanded ? "Show less" : "Read more"}
        </button>
      ) : null}
    </div>
  );
}

/**
 * An update inside a day of the Feed. Books and Movies & TV: who and what
 * on top, then the cover with the title, rating and review. Playlist
 * updates have their own row in the same frame.
 */
export function MediaUpdateRow(props: MediaUpdateRowProps) {
  const { update } = props;
  if (update.type === "playlist") {
    return (
      <PlaylistUpdateRow
        anchorId={updateAnchor(update.id)}
        canInteract={props.canInteract}
        comments={props.comments}
        commentsOpen={props.commentsOpen}
        likePending={props.likePending}
        menu={props.menu}
        onLike={props.onLike}
        onToggleComments={props.onToggleComments}
        update={update}
      />
    );
  }
  if (update.type === "github") {
    return (
      <GithubUpdateRow
        anchorId={updateAnchor(update.id)}
        canInteract={props.canInteract}
        comments={props.comments}
        commentsOpen={props.commentsOpen}
        likePending={props.likePending}
        menu={props.menu}
        onLike={props.onLike}
        onToggleComments={props.onToggleComments}
        update={update}
      />
    );
  }
  return <BookOrWatchRow {...props} update={update} />;
}

function BookOrWatchRow({
  update,
  isOwn,
  canInteract,
  likePending,
  commentsOpen,
  onLike,
  onToggleComments,
  comments,
  menu,
}: MediaUpdateRowProps & { update: FeedUpdateView & BookOrWatch }) {
  const verb = updateVerb(update);
  const kind = kindLabel(update);
  const sub = subtitle(update);
  const art = update.type === "book" ? update.coverUrl : update.posterUrl;
  const liked = update.type === "watch" && update.liked;
  const review = update.review?.trim() ? update.review : null;
  const spoilers = update.type === "book" && update.reviewHasSpoilers;

  return (
    <article
      aria-label={`${update.authorName ?? "Someone"}: ${verb}, ${update.title}`}
      className="flex gap-3 px-4 py-4 sm:px-5"
      data-testid="feed-update"
      data-update-key={update.id}
      id={updateAnchor(update.id)}
      data-update={`${update.type}-${update.event}`}
    >
      <div className="hidden sm:block">
        <AuthorAvatar author={update} />
      </div>
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-1.5 text-sm">
          <div className="sm:hidden">
            <AuthorAvatar author={update} size="sm" />
          </div>
          <AuthorName author={update} />
          <span className="shrink-0 text-muted-foreground max-[389px]:min-w-0 max-[389px]:shrink max-[389px]:truncate">
            · {verb}
          </span>
          <span className="ml-auto flex shrink-0 items-center gap-1.5">
            <Badge className="gap-1 text-xs" variant="outline">
              {kind.icon}
              {kind.label}
            </Badge>
            {menu}
          </span>
        </div>

        <div className="mt-2.5 flex gap-3">
          {isOwn ? (
            <OwnLink
              className="shrink-0 self-start transition-opacity hover:opacity-80"
              decorative
              update={update}
            >
              <Art src={art} />
            </OwnLink>
          ) : (
            <Art src={art} />
          )}
          <div className="min-w-0 flex-1">
            <h3 className="font-semibold text-base leading-snug">
              {isOwn ? (
                <OwnLink className="hover:underline" update={update}>
                  {update.title}
                </OwnLink>
              ) : (
                update.title
              )}
            </h3>
            {sub ? (
              <p className="truncate text-muted-foreground text-sm">{sub}</p>
            ) : null}
            {update.rating != null || liked ? (
              <div className="mt-1.5 flex flex-wrap items-center gap-2">
                {update.rating != null ? (
                  <Stars rating={update.rating} size="md" />
                ) : null}
                {liked ? (
                  <Heart
                    aria-label="Liked"
                    className="size-3.5 fill-red-500 text-red-500"
                    role="img"
                  />
                ) : null}
              </div>
            ) : null}
            {review ? <Review hasSpoilers={spoilers} text={review} /> : null}
          </div>
        </div>

        <ReactionButtons
          canInteract={canInteract}
          commentsCount={update.commentsCount}
          commentsOpen={comments ? commentsOpen : undefined}
          likePending={likePending}
          liked={update.didUserLike}
          likesCount={update.likesCount}
          noun="updates"
          onLike={onLike}
          onToggleComments={onToggleComments}
        />
        {comments ? (
          <Collapse isOpen={commentsOpen}>{comments}</Collapse>
        ) : null}
      </div>
    </article>
  );
}
