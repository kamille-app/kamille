import { parseUpdateKey } from "@/lib/feed/update-key";

/**
 * A post by its one id: `workout:<activity id>`, or the key of an update
 * (`update-key.ts`). `/api/v1` and reports name posts like this. Pure, so the
 * page and the server read it the same way.
 */
export type PostRef =
  { kind: "workout"; activityId: string } | { kind: "update"; key: string };

const WORKOUT = "workout:";
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export const workoutPostId = (activityId: string) => `${WORKOUT}${activityId}`;

/** Null for anything that is not exactly the id of a post. */
export function parsePostId(id: string): PostRef | null {
  if (id.startsWith(WORKOUT)) {
    const activityId = id.slice(WORKOUT.length);
    return UUID.test(activityId) ? { kind: "workout", activityId } : null;
  }
  return parseUpdateKey(id) ? { kind: "update", key: id } : null;
}

export function postIdOf(post: PostRef): string {
  return post.kind === "workout" ? workoutPostId(post.activityId) : post.key;
}

/** What kind of post it is, in words. */
export function postKindLabel(id: string): string {
  const post = parsePostId(id);
  if (post?.kind === "workout") {
    return "Workout";
  }
  switch (post && parseUpdateKey(post.key)?.kind) {
    case "book":
      return "Book update";
    case "watch-log":
    case "watch-episodes":
      return "Movies & TV update";
    case "spotify-playlist":
      return "Music update";
    case "github-week":
      return "GitHub week";
    default:
      return "Post";
  }
}
