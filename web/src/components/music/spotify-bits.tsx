import { Heart, Music } from "lucide-react";
import { useEffect, useState } from "react";
import { cn } from "@/lib/utils";

/**
 * A cover in a Music row: Spotify's artwork as it is (never cropped), or the
 * app's muted tile with a note when there is none, so names line up. A
 * playlist's cover can be a photo of any shape, so it takes `crop`, which
 * fills the square from the middle of the picture as Spotify does.
 */
export function Cover({
  src,
  crop = false,
}: {
  src: string | null | undefined;
  crop?: boolean;
}) {
  const frame = "size-12 shrink-0 rounded-sm lg:rounded-lg";
  return src ? (
    <img
      alt=""
      className={cn(frame, crop ? "object-cover" : "object-contain")}
      loading="lazy"
      referrerPolicy="no-referrer"
      src={src}
    />
  ) : (
    <span
      aria-hidden
      className={cn(
        frame,
        "flex items-center justify-center bg-muted text-muted-foreground"
      )}
      data-slot="cover-placeholder"
    >
      <Music className="size-5" />
    </span>
  );
}

/** Liked Songs cover drawn in the app; Spotify's artwork is not copied. */
export function HeartCover() {
  const frame = "size-12 shrink-0 rounded-sm lg:rounded-lg";
  return (
    <span
      aria-hidden
      className={cn(
        frame,
        "flex items-center justify-center bg-muted text-muted-foreground"
      )}
      data-slot="liked-songs-cover"
    >
      <Heart className="size-5 fill-current" />
    </span>
  );
}

/**
 * The large cover at the top of a playlist's page, cropped to a square from
 * the middle as Spotify does, or a muted tile when there is none. Spotify's
 * picture addresses stop working within a day, so one that no longer loads
 * gives way to the tile until the next sync brings a new one.
 */
export function PlaylistCover({
  src,
  liked = false,
}: {
  src: string | null;
  liked?: boolean;
}) {
  const [failed, setFailed] = useState<string | null>(null);
  const frame = "size-40 shrink-0 rounded-[4px] lg:size-48 lg:rounded-[8px]";
  if (src && src !== failed)
    return (
      <img
        alt=""
        className={cn(frame, "object-cover")}
        onError={() => setFailed(src)}
        referrerPolicy="no-referrer"
        src={src}
      />
    );
  const Icon = liked ? Heart : Music;
  return (
    <span
      aria-hidden
      className={cn(
        frame,
        "flex items-center justify-center bg-muted text-muted-foreground"
      )}
      data-slot={liked ? "liked-songs-cover" : "cover-placeholder"}
    >
      <Icon className={cn("size-16", liked && "fill-current")} />
    </span>
  );
}

/** A name that opens its page on Spotify, as every Music list shows it. */
export function SpotifyLink({ item }: { item: { name: string; url: string } }) {
  return (
    <a
      className="hover:underline"
      href={item.url}
      target="_blank"
      rel="noreferrer"
    >
      {item.name}
    </a>
  );
}

/** The Spotify icon at the end of a row, linking to the item on Spotify. */
export function SpotifyMark({ name, url }: { name: string; url: string }) {
  return (
    <a
      className="shrink-0"
      href={url}
      target="_blank"
      rel="noreferrer"
      aria-label={`View ${name} on Spotify`}
    >
      <img className="size-6" src="/assets/spotify.svg" alt="Spotify" />
    </a>
  );
}

/**
 * The rows still inside their lifetime. An open page must stop showing
 * expired Spotify content even if a refetch fails, so this re-renders when
 * the next one ends.
 */
export function useUnexpired<T extends { expiresAt: number }>(rows: T[]) {
  const [, setClock] = useState(0);
  const now = Date.now();
  const visible = rows.filter((row) => row.expiresAt > now);
  const nextExpiry = visible.reduce(
    (next, row) => Math.min(next, row.expiresAt),
    Infinity
  );
  useEffect(() => {
    if (!Number.isFinite(nextExpiry)) return;
    const timer = window.setTimeout(
      () => setClock(Date.now()),
      Math.min(nextExpiry - Date.now(), 2_147_483_647)
    );
    return () => window.clearTimeout(timer);
  }, [nextExpiry, now]);
  return visible;
}

/** A value that follows `value` once it has stopped changing for `ms`. */
export function useDebounced<T>(value: T, ms: number) {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(value), ms);
    return () => window.clearTimeout(timer);
  }, [value, ms]);
  return settled;
}
