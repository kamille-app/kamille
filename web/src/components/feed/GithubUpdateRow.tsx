import { GitCommitHorizontal } from "lucide-react";
import type { ReactNode } from "react";
import { AuthorAvatar, AuthorName } from "@/components/feed/FeedAuthor";
import { ReactionButtons } from "@/components/feed/ReactionButtons";
import { Collapse } from "@/components/motion/Collapse";
import { Badge } from "@/components/ui/badge";
import {
  githubWeekLabel,
  githubWeekLine,
} from "@/integrations/github/friend-view";
import type {
  FeedGithubUpdate,
  FeedUpdateView,
} from "@/lib/feed/media-updates";

type GithubUpdateRowProps = {
  update: FeedUpdateView & FeedGithubUpdate;
  anchorId: string;
  canInteract: boolean;
  likePending: boolean;
  commentsOpen: boolean;
  onLike: () => void;
  onToggleComments: () => void;
  comments?: ReactNode;
  /** Report and block, for someone else's post. */
  menu?: ReactNode;
};

/** One completed week of GitHub totals. No repository names. */
export function GithubUpdateRow({
  update,
  anchorId,
  canInteract,
  likePending,
  commentsOpen,
  onLike,
  onToggleComments,
  comments,
  menu,
}: GithubUpdateRowProps) {
  const line = githubWeekLine(update.counts);
  const week = githubWeekLabel(update.monday);
  return (
    <article
      aria-label={`${update.authorName ?? "Someone"}: ${week}, ${line}`}
      className="flex gap-3 px-4 py-4 sm:px-5"
      data-testid="feed-update"
      data-update="github-week"
      data-update-key={update.id}
      id={anchorId}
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
            · {week}
          </span>
          <span className="ml-auto flex shrink-0 items-center gap-1.5">
            <Badge className="gap-1 text-xs" variant="outline">
              <GitCommitHorizontal className="size-3" />
              GitHub
            </Badge>
            {menu}
          </span>
        </div>
        <p className="mt-2.5 font-semibold text-base leading-snug">{line}</p>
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
