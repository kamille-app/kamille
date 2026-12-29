import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { useEffect, useId, useState, type ReactNode } from "react";
import {
  booksAreEmpty,
  filmSubtitle,
  formatFinishedOn,
  formatMediaAgo,
  mediaHeading,
  mediaLayout,
  musicIsEmpty,
  progressLabel,
  readingProgress,
  type BooksHalf,
  type DashboardMedia,
  type MediaArtist,
  type MediaFinished,
  type MediaPlay,
  type MediaReading,
  type MediaTrack,
  type MusicHalf,
  type WatchedFilm,
  type WatchingHalf,
  type WatchingShow,
} from "@/lib/dashboard/media-view";
import { LoadFailure } from "@/components/LoadFailure";
import { Stars } from "@/components/media/Stars";
import { cn } from "@/lib/utils";

export function RecentMedia({ enabled }: { enabled: boolean }) {
  if (!enabled) return null;
  return <RecentMediaLoader />;
}

function RecentMediaLoader() {
  const now = useTickingNow();
  const query = useQuery({
    queryKey: ["dashboard", "media"],
    queryFn: fetchMedia,
  });
  if (!query.data) {
    return query.isError ? (
      <LoadFailure onRetry={query.refetch}>
        Couldn't load your recent media.
      </LoadFailure>
    ) : null;
  }
  const box = <RecentMediaBox data={query.data} now={now} />;
  // With nothing to show there is nothing that could be out of date.
  if (!(query.isError && mediaHeading(query.data))) return box;
  return (
    <div className="flex min-w-0 flex-col gap-3">
      {box}
      <LoadFailure onRetry={query.refetch}>
        Couldn't refresh your recent media, so it may be out of date.
      </LoadFailure>
    </div>
  );
}

async function fetchMedia(): Promise<DashboardMedia> {
  const response = await fetch("/api/dashboard/media");
  if (!response.ok) {
    throw new Error("Could not load recent media");
  }
  return response.json() as Promise<DashboardMedia>;
}

function useTickingNow(): Date {
  const [now, setNow] = useState(() => new Date());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(new Date()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

export function RecentMediaBox({
  data,
  now = new Date(),
}: {
  data: DashboardMedia;
  now?: Date;
}) {
  const heading = mediaHeading(data);
  const layout = mediaLayout(data);
  const titleId = useId();
  if (!heading || !layout) return null;
  const alone = layout === "single";
  const synced = data.syncedAt
    ? formatMediaAgo(new Date(data.syncedAt), now)
    : null;
  let placed = false;
  const edge = (): PaneEdge => {
    if (!placed) {
      placed = true;
      return "none";
    }
    return layout === "triple" ? "triple" : "split";
  };

  return (
    <section
      aria-labelledby={titleId}
      className="@container/media surface-content min-w-0 overflow-hidden rounded-[12px]"
      data-testid="recent-media"
    >
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 border-border border-b px-[18px] py-3">
        <div className="flex min-w-0 flex-wrap items-center gap-2.5">
          <h2 className="font-semibold text-[13px] leading-[18px]" id={titleId}>
            {heading}
          </h2>
          {data.music ? <SourceChip name="Spotify" /> : null}
          {data.books && data.hardcover ? (
            <SourceChip name="Hardcover" />
          ) : null}
        </div>
        {synced ? (
          <p className="shrink-0 text-[11.5px] text-muted-foreground leading-4 tabular-nums">
            Synced {synced}
          </p>
        ) : null}
      </div>
      <div
        className={cn(
          "grid min-w-0 grid-cols-1",
          layout === "split" && "@min-[720px]/media:grid-cols-[1.12fr_1fr]",
          // 900px is under the ~960–985px card left by a 1280px window with the sidebar open.
          layout === "triple" && "@min-[900px]/media:grid-cols-3"
        )}
        data-layout={layout}
      >
        {data.music ? (
          <MusicPane
            dense={layout === "triple"}
            edge={edge()}
            music={data.music}
            now={now}
            single={alone}
          />
        ) : null}
        {data.books ? (
          <BooksPane
            books={data.books}
            edge={edge()}
            now={now}
            single={alone}
          />
        ) : null}
        {data.watching ? (
          <WatchingPane edge={edge()} now={now} watching={data.watching} />
        ) : null}
      </div>
    </section>
  );
}

function SourceChip({ name }: { name: string }) {
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full border border-border bg-background px-2 py-0.5 font-medium text-[11px] text-muted-foreground leading-[14px]">
      <span
        aria-hidden="true"
        className="size-1.5 shrink-0 rounded-full bg-chart-2 ring-2 ring-chart-2/20"
      />
      {name}
    </span>
  );
}

type PaneEdge = "none" | "split" | "triple";

function paneClass(edge: PaneEdge): string {
  return cn(
    "@container/pane flex min-w-0 flex-col gap-4 px-[18px] pt-4 pb-[18px]",
    edge === "split" &&
      "border-border border-t @min-[720px]/media:border-t-0 @min-[720px]/media:border-l",
    edge === "triple" &&
      "border-border border-t @min-[900px]/media:border-t-0 @min-[900px]/media:border-l"
  );
}

function MusicPane({
  music,
  now,
  single,
  edge,
  dense,
}: {
  music: MusicHalf;
  now: Date;
  single: boolean;
  edge: PaneEdge;
  dense: boolean;
}) {
  const recent = music.recent.length > 0;
  const tops = music.topArtists.length > 0 || music.topTracks.length > 0;
  return (
    <div className={paneClass(edge)} data-media-half="music">
      <PaneHead icon={<MusicIcon />} title="Music" to="/dashboard/music">
        Open Music
      </PaneHead>
      {musicIsEmpty(music) ? (
        <QuietLine>Nothing played recently</QuietLine>
      ) : (
        <Split columns={single && recent && tops}>
          {recent ? <RecentPlays now={now} plays={music.recent} /> : null}
          {tops ? (
            <TopLists
              artists={music.topArtists}
              dense={dense}
              tracks={music.topTracks}
            />
          ) : null}
        </Split>
      )}
    </div>
  );
}

function BooksPane({
  books,
  edge,
  now,
  single,
}: {
  books: BooksHalf;
  edge: PaneEdge;
  now: Date;
  single: boolean;
}) {
  const reading = books.reading.length > 0;
  const finished = books.finished.length > 0;
  return (
    <div className={paneClass(edge)} data-media-half="books">
      <PaneHead icon={<BookIcon />} title="Books" to="/dashboard/books">
        Open Books
      </PaneHead>
      {booksAreEmpty(books) ? (
        <QuietLine>No books on your shelves yet</QuietLine>
      ) : (
        <Split columns={single && reading && finished}>
          {reading ? <ReadingNow books={books.reading} /> : null}
          {finished ? (
            <FinishedRecently books={books.finished} now={now} />
          ) : null}
        </Split>
      )}
    </div>
  );
}

function WatchingPane({
  watching,
  edge,
  now,
}: {
  watching: WatchingHalf;
  edge: PaneEdge;
  now: Date;
}) {
  return (
    <div className={paneClass(edge)} data-media-half="watching">
      <PaneHead icon={<FilmIcon />} title="Movies & TV" to="/dashboard/movies">
        Open Movies & TV
      </PaneHead>
      <div className="flex min-w-0 flex-col gap-[18px]">
        <RecentlyWatched films={watching.films} now={now} />
        <WatchingNow shows={watching.shows} />
      </div>
    </div>
  );
}

function RecentlyWatched({ films, now }: { films: WatchedFilm[]; now: Date }) {
  return (
    <div className="min-w-0">
      <SectionLabel>Recently watched</SectionLabel>
      {films.length === 0 ? (
        <QuietLine>Nothing watched recently</QuietLine>
      ) : (
        <div className="flex min-w-0 flex-col gap-1.5">
          {films.map((film) => {
            const subtitle = filmSubtitle(film.year, film.director);
            const when = film.watchedOn
              ? formatFinishedOn(film.watchedOn, 1, now)
              : null;
            return (
              <WatchingRow
                className="flex min-h-[60px] min-w-0 items-center gap-2.5 rounded-[8px] border border-transparent bg-background px-2.5 py-2"
                entryId={film.entryId}
                key={film.id}
                section="diary"
              >
                <Art className="h-12 w-8 rounded-[5px]" src={film.posterUrl} />
                <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                  <div className="flex min-w-0 items-center gap-[5px]">
                    <div className="truncate font-medium text-[13px] leading-[18px]">
                      {film.title}
                    </div>
                    {film.rewatch ? <RewatchMark /> : null}
                  </div>
                  {subtitle ? (
                    <div className="truncate text-[11.5px] text-muted-foreground leading-[15px]">
                      {subtitle}
                    </div>
                  ) : null}
                </div>
                {when || film.liked || film.rating != null ? (
                  <div className="flex shrink-0 flex-col items-end gap-1">
                    {when || film.liked ? (
                      <div className="flex items-center gap-[5px]">
                        {when ? (
                          <time
                            className="text-[11px] text-muted-foreground leading-[15px] tabular-nums"
                            dateTime={film.watchedOn ?? undefined}
                          >
                            {when}
                          </time>
                        ) : null}
                        {film.liked ? <LikedMark /> : null}
                      </div>
                    ) : null}
                    {film.rating != null ? (
                      <Stars rating={film.rating} />
                    ) : null}
                  </div>
                ) : null}
              </WatchingRow>
            );
          })}
        </div>
      )}
    </div>
  );
}

function WatchingNow({ shows }: { shows: WatchingShow[] }) {
  return (
    <div className="min-w-0">
      <SectionLabel>Watching now</SectionLabel>
      {shows.length === 0 ? (
        <QuietLine>No shows in progress</QuietLine>
      ) : (
        <div className="flex min-w-0 flex-col gap-1.5">
          {shows.map((show) => (
            <WatchingRow
              className="flex min-h-16 min-w-0 items-center gap-2.5 rounded-[8px] border border-border bg-muted px-2.5 py-2"
              entryId={show.id}
              key={show.id}
              section="tv-watching"
            >
              <Art className="h-12 w-8 rounded-[5px]" src={show.posterUrl} />
              <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                <div className="truncate font-medium text-[13px] leading-[18px]">
                  {show.title}
                </div>
                {show.caption ? (
                  <div className="truncate text-[11.5px] text-muted-foreground leading-[15px]">
                    {show.caption}
                  </div>
                ) : null}
                {show.caption ? (
                  <div
                    aria-label={`${show.title} progress`}
                    aria-valuemax={100}
                    aria-valuemin={0}
                    aria-valuenow={show.percent}
                    className="mt-[5px] h-1 overflow-hidden rounded-[2px] bg-foreground/15"
                    role="progressbar"
                  >
                    <div
                      className="h-full rounded-[2px] bg-foreground/45"
                      style={{ width: `${show.percent}%` }}
                    />
                  </div>
                ) : null}
              </div>
            </WatchingRow>
          ))}
        </div>
      )}
    </div>
  );
}

function Split({
  columns,
  children,
}: {
  columns: boolean;
  children: ReactNode;
}) {
  return (
    <div
      className={cn(
        "grid min-w-0 items-start",
        columns ? "gap-6 @min-[560px]/pane:grid-cols-2" : "gap-4"
      )}
      data-section-gap={columns ? "24" : "16"}
      data-split={columns ? "columns" : undefined}
    >
      {children}
    </div>
  );
}

function PaneHead({
  title,
  icon,
  to,
  children,
}: {
  title: string;
  icon: ReactNode;
  to: "/dashboard/music" | "/dashboard/books" | "/dashboard/movies";
  children: string;
}) {
  const className =
    "inline-flex shrink-0 items-center gap-1 whitespace-nowrap font-medium text-[11.5px] text-muted-foreground leading-4 hover:text-foreground";
  return (
    <div className="flex min-w-0 items-center justify-between gap-2.5">
      <div className="flex min-w-0 items-center gap-2">
        {icon}
        <h3 className="truncate font-semibold text-[13.5px] leading-[18px]">
          {title}
        </h3>
      </div>
      <Link className={className} to={to}>
        {children}
        <span aria-hidden="true">→</span>
      </Link>
    </div>
  );
}

function QuietLine({ children }: { children: string }) {
  return (
    <p className="text-[12.5px] text-muted-foreground leading-[18px]">
      {children}
    </p>
  );
}

function SectionLabel({ children }: { children: string }) {
  return (
    <h4 className="mb-2 truncate font-semibold text-[10.5px] text-muted-foreground uppercase leading-[14px] tracking-[0.04em]">
      {children}
    </h4>
  );
}

const linkedRow =
  "w-full cursor-pointer text-inherit no-underline outline-none hover:bg-accent focus-visible:z-10 focus-visible:ring-2 focus-visible:ring-ring/30";

function MusicRow({
  href,
  className,
  children,
}: {
  href: string | null;
  className: string;
  children: ReactNode;
}) {
  if (!href) {
    return (
      <div className={className} data-media-row="">
        {children}
      </div>
    );
  }
  return (
    <a
      className={cn(className, linkedRow)}
      data-media-row=""
      href={href}
      rel="noreferrer"
      target="_blank"
    >
      {children}
    </a>
  );
}

function BookRow({
  bookId,
  shelf,
  className,
  children,
}: {
  bookId: string;
  shelf: "currently_reading" | "read";
  className: string;
  children: ReactNode;
}) {
  return (
    <Link
      className={cn(className, linkedRow)}
      data-media-row=""
      search={{ book: bookId, detail: "open", shelf }}
      to="/dashboard/books"
    >
      {children}
    </Link>
  );
}

function WatchingRow({
  entryId,
  section,
  className,
  children,
}: {
  entryId: string;
  section: "diary" | "tv-watching";
  className: string;
  children: ReactNode;
}) {
  return (
    <Link
      className={cn(className, linkedRow)}
      data-media-row=""
      search={{ detail: "open", entry: entryId, section }}
      to="/dashboard/movies"
    >
      {children}
    </Link>
  );
}

function RecentPlays({ plays, now }: { plays: MediaPlay[]; now: Date }) {
  return (
    <div className="min-w-0">
      <SectionLabel>Recently played</SectionLabel>
      <div className="flex min-w-0 flex-col gap-1.5">
        {plays.map((play) => (
          <MusicRow
            className="flex min-w-0 items-center gap-2.5 rounded-[8px] border border-border bg-muted px-2 py-1.5 transition-colors hover:border-border hover:bg-accent"
            href={play.url}
            key={`${play.id}:${play.playedAt}`}
          >
            <Art className="size-9 rounded-[5px]" src={play.imageUrl} />
            <div className="min-w-0 flex-1">
              <div className="truncate font-semibold text-[12.5px] leading-4">
                {play.name}
              </div>
              {play.artists ? (
                <div className="truncate text-[11.5px] text-muted-foreground leading-[15px]">
                  {play.artists}
                </div>
              ) : null}
            </div>
            <time
              className="shrink-0 text-[11px] text-muted-foreground leading-[14px] tabular-nums"
              dateTime={play.playedAt}
            >
              {formatMediaAgo(new Date(play.playedAt), now)}
            </time>
          </MusicRow>
        ))}
      </div>
    </div>
  );
}

function TopLists({
  artists,
  tracks,
  dense = false,
}: {
  artists: MediaArtist[];
  tracks: MediaTrack[];
  /** Three-column card: the two lists share a ~330px pane, so they split earlier and closer. */
  dense?: boolean;
}) {
  const both = artists.length > 0 && tracks.length > 0;
  return (
    <div
      className={cn(
        "grid min-w-0 gap-3.5",
        both &&
          (dense
            ? "grid-cols-1 @min-[280px]/pane:grid-cols-2 @min-[280px]/pane:!gap-2.5"
            : "grid-cols-1 @min-[420px]/pane:grid-cols-2")
      )}
      data-tops={dense ? "dense" : "regular"}
    >
      {artists.length > 0 ? (
        <div className="min-w-0">
          <SectionLabel>
            {dense ? "Top artists · 4w" : "Top artists · 4 weeks"}
          </SectionLabel>
          <ol className="flex flex-col gap-1.5">
            {artists.map((artist, index) => (
              <li className="min-w-0" key={artist.id}>
                <MusicRow
                  className="flex w-full min-w-0 items-center gap-2 rounded-[6px] border border-border/70 bg-background px-2 py-[5px]"
                  href={artist.url}
                >
                  <Rank number={index + 1} />
                  <Art
                    className="size-[22px] rounded-full"
                    src={artist.imageUrl}
                  />
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium text-[12px] leading-[15px]">
                      {artist.name}
                    </div>
                    {artist.genre ? (
                      <div className="truncate text-[11px] text-muted-foreground leading-[14px]">
                        {artist.genre}
                      </div>
                    ) : null}
                  </div>
                </MusicRow>
              </li>
            ))}
          </ol>
        </div>
      ) : null}
      {tracks.length > 0 ? (
        <div className="min-w-0">
          <SectionLabel>
            {dense ? "Top tracks · 4w" : "Top tracks · 4 weeks"}
          </SectionLabel>
          <ol className="flex flex-col gap-1.5">
            {tracks.map((track, index) => (
              <li className="min-w-0" key={track.id}>
                <MusicRow
                  className="flex w-full min-w-0 items-center gap-2 rounded-[6px] border border-border/70 bg-background px-2 py-[5px]"
                  href={track.url}
                >
                  <Rank number={index + 1} />
                  <div className="min-w-0 flex-1">
                    <div className="truncate font-medium text-[12px] leading-[15px]">
                      {track.name}
                    </div>
                    {track.artists ? (
                      <div className="truncate text-[11px] text-muted-foreground leading-[14px]">
                        {track.artists}
                      </div>
                    ) : null}
                  </div>
                </MusicRow>
              </li>
            ))}
          </ol>
        </div>
      ) : null}
    </div>
  );
}

function ReadingNow({ books }: { books: MediaReading[] }) {
  return (
    <div className="min-w-0">
      <SectionLabel>Currently reading</SectionLabel>
      <div className="flex min-w-0 flex-col gap-2">
        {books.map((book) => {
          const progress = readingProgress(book);
          const label = progressLabel(progress);
          return (
            <BookRow
              bookId={book.id}
              className="flex min-w-0 items-center gap-3 overflow-hidden rounded-[8px] border border-border bg-muted px-2.5 py-2 transition-colors hover:bg-accent"
              key={book.id}
              shelf="currently_reading"
            >
              <Art
                className="h-[50px] w-[34px] rounded-[4px]"
                src={book.coverUrl}
              />
              <div className="flex min-w-0 flex-1 flex-col gap-1">
                <div className="truncate font-semibold text-[12.5px] leading-4">
                  {book.title}
                </div>
                {book.authors ? (
                  <div className="truncate text-[11.5px] text-muted-foreground leading-[15px]">
                    {book.authors}
                  </div>
                ) : null}
                {progress.kind !== "none" && label ? (
                  <div className="mt-0.5 flex min-w-0 items-center gap-2">
                    <div
                      aria-label={`${book.title} progress`}
                      aria-valuemax={100}
                      aria-valuemin={0}
                      aria-valuenow={progress.percent}
                      className="h-1 min-w-0 flex-1 overflow-hidden rounded-full bg-border"
                      role="progressbar"
                    >
                      <div
                        className="h-full rounded-full bg-primary"
                        style={{ width: `${progress.percent}%` }}
                      />
                    </div>
                    <span className="shrink-0 whitespace-nowrap text-[11px] text-muted-foreground leading-[14px] tabular-nums">
                      {label}
                    </span>
                  </div>
                ) : null}
              </div>
            </BookRow>
          );
        })}
      </div>
    </div>
  );
}

function FinishedRecently({
  books,
  now,
}: {
  books: MediaFinished[];
  now: Date;
}) {
  return (
    <div className="min-w-0">
      <SectionLabel>Finished recently</SectionLabel>
      <div className="flex min-w-0 flex-col gap-1.5">
        {books.map((book) => {
          const when = book.finishedOn
            ? formatFinishedOn(book.finishedOn, book.finishPrecision, now)
            : null;
          const meta = [book.authors, when].filter(Boolean).join(" · ");
          return (
            <BookRow
              bookId={book.id}
              className="flex min-w-0 items-center gap-2.5 overflow-hidden rounded-[6px] border border-border/70 bg-background px-2 py-1.5"
              key={book.id}
              shelf="read"
            >
              <Art className="h-9 w-6 rounded-[3px]" src={book.coverUrl} />
              <div className="min-w-0 flex-1">
                <div className="truncate font-semibold text-[12px] leading-[15px]">
                  {book.title}
                </div>
                {meta ? (
                  <div className="truncate text-[11px] text-muted-foreground leading-[14px]">
                    {meta}
                  </div>
                ) : null}
              </div>
              {book.rating != null ? <Stars rating={book.rating} /> : null}
            </BookRow>
          );
        })}
      </div>
    </div>
  );
}

function Rank({ number }: { number: number }) {
  return (
    <span className="w-3 shrink-0 text-center font-semibold text-[11px] text-muted-foreground tabular-nums">
      {number}
    </span>
  );
}

function Art({ src, className }: { src: string | null; className: string }) {
  const frame = cn(
    "shrink-0 border border-border bg-muted object-cover",
    className
  );
  if (!src) return <span aria-hidden="true" className={frame} />;
  return (
    <img alt="" className={frame} referrerPolicy="no-referrer" src={src} />
  );
}

function MusicIcon() {
  return (
    <svg
      aria-hidden="true"
      className="size-[15px] shrink-0 text-primary"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
    >
      <path d="M9 18V6l11-2v12" />
      <circle cx="6.5" cy="18" r="2.5" />
      <circle cx="17.5" cy="16" r="2.5" />
    </svg>
  );
}

function FilmIcon() {
  return (
    <svg
      aria-hidden="true"
      className="size-[15px] shrink-0 text-primary"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
    >
      <rect height="16" rx="2" width="20" x="2" y="4" />
      <line x1="2" x2="22" y1="9" y2="9" />
      <line x1="7" x2="10" y1="4" y2="9" />
      <line x1="14" x2="17" y1="4" y2="9" />
    </svg>
  );
}

function RewatchMark() {
  return (
    <svg
      aria-label="Rewatch"
      className="size-[11px] shrink-0 text-muted-foreground"
      fill="none"
      role="img"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="2"
      viewBox="0 0 24 24"
    >
      <polyline points="17 1 21 5 17 9" />
      <path d="M3 11V9a4 4 0 0 1 4-4h14" />
      <polyline points="7 23 3 19 7 15" />
      <path d="M21 13v2a4 4 0 0 1-4 4H3" />
    </svg>
  );
}

function LikedMark() {
  return (
    <svg
      aria-label="Liked"
      className="size-3 shrink-0 fill-chart-4 text-chart-4"
      role="img"
      viewBox="0 0 24 24"
    >
      <path d="M12 21.35l-1.45-1.32C5.4 15.36 2 12.28 2 8.5 2 5.42 4.42 3 7.5 3c1.74 0 3.41.81 4.5 2.09C13.09 3.81 14.76 3 16.5 3 19.58 3 22 5.42 22 8.5c0 3.78-3.4 6.86-8.55 11.54L12 21.35z" />
    </svg>
  );
}

function BookIcon() {
  return (
    <svg
      aria-hidden="true"
      className="size-[15px] shrink-0 text-primary"
      fill="none"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
    >
      <path d="M4 19.5A2.5 2.5 0 0 1 6.5 17H20" />
      <path d="M6.5 2H20v20H6.5A2.5 2.5 0 0 1 4 19.5v-15A2.5 2.5 0 0 1 6.5 2z" />
    </svg>
  );
}
