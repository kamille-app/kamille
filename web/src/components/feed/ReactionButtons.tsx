import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Heart, MessageCircle } from "lucide-react";
import { m } from "motion/react";
import { MotionProvider } from "@/components/motion/MotionProvider";

type ReactionButtonsProps = {
  liked: boolean;
  likesCount: number;
  commentsCount: number;
  canInteract: boolean;
  likePending: boolean;
  /** Undefined when there is no comments panel to open. */
  commentsOpen?: boolean;
  onLike: () => void;
  onToggleComments: () => void;
  /** What the like is on, for the sign-in hint: "activities", "updates". */
  noun: string;
  /** Shown at the end of the row, such as the source or a Whoop badge. */
  trailing?: ReactNode;
};

/**
 * The like and comment buttons under a Feed row. Workouts and book and
 * Movies & TV updates share them, so both read and behave the same.
 */
export function ReactionButtons({
  liked,
  likesCount,
  commentsCount,
  canInteract,
  likePending,
  commentsOpen,
  onLike,
  onToggleComments,
  noun,
  trailing,
}: ReactionButtonsProps) {
  return (
    <div className="-ml-2.5 mt-2 flex flex-wrap items-center gap-x-1 gap-y-2">
      <MotionProvider>
        <Button
          // Not `disabled` while it saves: that would drop keyboard focus.
          aria-disabled={likePending || undefined}
          aria-pressed={liked}
          asChild
          disabled={!canInteract}
          size="sm"
          title={canInteract ? undefined : `Sign in to like ${noun}`}
          variant="ghost"
        >
          <m.button
            onClick={likePending ? undefined : onLike}
            whileTap={{ scale: 0.96 }}
          >
            <Heart
              className={`h-4 w-4 ${liked ? "fill-red-500 text-red-500" : ""}`}
            />
            <span className="metric">{likesCount}</span>
            <span className="sr-only">likes</span>
          </m.button>
        </Button>
      </MotionProvider>
      <Button
        aria-expanded={commentsOpen}
        disabled={!canInteract}
        onClick={onToggleComments}
        size="sm"
        title={canInteract ? undefined : "Sign in to view comments"}
        variant="ghost"
      >
        <MessageCircle className="h-4 w-4" />
        <span className="metric">{commentsCount}</span>
        <span className="sr-only">comments</span>
      </Button>
      {trailing ? (
        <span className="ml-auto flex flex-wrap items-center justify-end gap-1.5">
          {trailing}
        </span>
      ) : null}
    </div>
  );
}
