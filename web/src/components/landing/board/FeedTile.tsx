import { Heart } from "lucide-react";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { story } from "../sample-week";
import { Tile } from "./Tile";

type Post = {
  id: string;
  who: string;
  did: string;
  what: string;
  detail: string;
  likes: number;
};

/** From the oldest to the newest. */
const FRIENDS: Post[] = [
  {
    id: "maya-row",
    who: "Maya",
    did: "logged",
    what: "Easy row",
    detail: "5 km · 26 min",
    likes: 1,
  },
  {
    id: "jonas-legs",
    who: story.friends.lifter,
    did: "logged",
    what: "Lower body",
    detail: "50 min",
    likes: 2,
  },
  {
    id: "maya",
    who: "Maya",
    did: "watched",
    what: "The General",
    detail: "4.5 of 5 stars",
    likes: 2,
  },
  {
    id: "jonas",
    who: "Jonas",
    did: "finished reading",
    what: "Walden",
    detail: "4 of 5 stars",
    likes: 1,
  },
  {
    id: "ines",
    who: "Ines",
    did: "logged",
    what: "Morning swim",
    detail: "1.2 km · 34 min",
    likes: 3,
  },
  {
    id: "maya-book",
    who: "Maya",
    did: "started reading",
    what: "Middlemarch",
    detail: "Book",
    likes: 0,
  },
];

const OWN: Post = {
  id: "own",
  who: "Sophie",
  did: "logged",
  what: "Upper body",
  detail: "Only friends see this",
  likes: 0,
};

/** How many posts are there at first, and how many fit in the tile. */
const START = 4;
const FIT = 4;

export function FeedTile({ ownPost }: { ownPost: boolean }) {
  const [arrived, setArrived] = useState(START);
  const [liked, setLiked] = useState<readonly string[]>([]);
  const all = arrived === FRIENDS.length;
  const posts = [
    ...(ownPost ? [OWN] : []),
    ...FRIENDS.slice(0, arrived).reverse(),
  ].slice(0, FIT);

  return (
    <Tile
      id="feed"
      title="Friends"
      note="Like a post or leave a comment. Nobody can just follow you."
    >
      <ol className="feed-list" aria-live="polite">
        {posts.map((post) => {
          const on = liked.includes(post.id);
          return (
            <li key={post.id}>
              <span aria-hidden className="feed-face" data-who={post.who}>
                {post.who[0]}
              </span>
              <p>
                <span>
                  <b>{post.who}</b> {post.did}
                </span>
                <strong className="landing-title">{post.what}</strong>
                <span>{post.detail}</span>
              </p>
              <button
                type="button"
                aria-pressed={on}
                aria-label={`Like ${post.who}’s ${post.what}`}
                onClick={() =>
                  setLiked(
                    on
                      ? liked.filter((id) => id !== post.id)
                      : [...liked, post.id]
                  )
                }
              >
                <Heart aria-hidden />
                {post.likes + (on ? 1 : 0)}
              </button>
            </li>
          );
        })}
      </ol>
      <Button
        type="button"
        className="w-full"
        variant="secondary"
        onClick={() => setArrived(all ? START : arrived + 1)}
      >
        {all ? "Back to the start" : "What else is new?"}
      </Button>
    </Tile>
  );
}
