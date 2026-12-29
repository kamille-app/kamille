import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { Fragment, useMemo, useRef, useState } from "react";
import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import { watchingFetch } from "@/components/watching/api";
import type { CatalogSummary, WatchEntry } from "@/components/watching/model";
import type { Filmography, MoviePeople } from "@/lib/watching/filmography";
import styles from "@/components/watching/movies.module.css";

type Person = MoviePeople["actors"][number];
type OpenMovie = (title: CatalogSummary, entry?: WatchEntry) => void;

const cache = {
  retry: false,
  staleTime: 5 * 60_000,
  refetchOnWindowFocus: false,
};
const PAGE_SIZE = 30;

export function MovieCredits({
  title,
  fallback,
  runtime,
  genres,
  entries,
  onOpenMovie,
}: {
  title: CatalogSummary;
  fallback: string;
  runtime: string | null;
  genres: CatalogSummary["genres"];
  entries: WatchEntry[];
  onOpenMovie?: OpenMovie;
}) {
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const pendingLog = useRef<CatalogSummary | null>(null);
  const [person, setPerson] = useState<Person | null>(null);
  const url = `/api/watching/movies/${title.id}/credits`;
  const queryKey = ["movie-credits", title.id];
  // A normal selection must never spend a TMDB request on an old cast.
  const local = useQuery({
    ...cache,
    queryKey,
    enabled: !!onOpenMovie && !title.detailsExpired,
    queryFn: ({ signal }) => watchingFetch<MoviePeople>(url, { signal }),
  });
  const sync = useMutation({
    mutationFn: () => watchingFetch<MoviePeople>(`${url}?sync=1`),
    onSuccess: (people) => client.setQueryData(queryKey, people),
    retry: false,
  });
  const people = onOpenMovie ? local.data : undefined;
  const directors = people?.directors ?? [];
  const actors = people?.actors ?? [];

  function showCast() {
    setPerson(null);
    setOpen(true);
    if (!people?.complete && !sync.isPending) sync.mutate();
  }

  function links(group: Person[]) {
    return group.map((member, index) => (
      <Fragment key={member.id}>
        {index ? ", " : null}
        <button
          className={styles.creditLink}
          aria-haspopup="dialog"
          type="button"
          onClick={() => {
            setPerson(member);
            setOpen(true);
          }}
        >
          {member.name}
        </button>
      </Fragment>
    ));
  }

  return (
    <>
      <div className={styles.inspectorMeta}>
        {directors.length ? (
          <div>
            {title.year != null ? `${title.year} · ` : null}
            {links(directors)}
          </div>
        ) : fallback ? (
          <div>{fallback}</div>
        ) : null}
        {runtime ? <div>{runtime}</div> : null}
      </div>
      {genres.length ? (
        <div className={styles.genres}>
          {genres.map((genre) => (
            <span className={styles.genre} key={genre.id}>
              {genre.name}
            </span>
          ))}
        </div>
      ) : null}
      {onOpenMovie &&
      (actors.length > 0 || (people && !people.complete) || local.isError) ? (
        <div className={styles.castLine}>
          {actors.length ? <>Cast · {links(actors.slice(0, 2))} · </> : null}
          <button
            type="button"
            className={styles.creditLink}
            aria-haspopup="dialog"
            onClick={showCast}
          >
            {people?.complete
              ? `Full cast (${actors.length})`
              : "Cast & directors"}
          </button>
        </div>
      ) : null}
      {open && onOpenMovie ? (
        <Dialog open onOpenChange={setOpen}>
          <DialogContent
            className={styles.panel}
            aria-describedby={undefined}
            onCloseAutoFocus={() => {
              // Let this dialog return focus to the director or cast link
              // before the log dialog records its opener.
              const movie = pendingLog.current;
              pendingLog.current = null;
              if (movie) queueMicrotask(() => onOpenMovie(movie));
            }}
            onKeyDown={(event) => {
              if (event.key === "Escape") event.stopPropagation();
            }}
          >
            <div className={styles.creditHeading}>
              {person ? (
                <button
                  className={styles.backToCast}
                  type="button"
                  onClick={showCast}
                >
                  <ChevronLeft aria-hidden size={14} /> Cast & directors
                </button>
              ) : null}
              <DialogTitle className={styles.modalTitle}>
                {person?.name ?? "Cast & directors"}
              </DialogTitle>
              <p className={styles.quiet}>
                {person ? "Other movies" : title.title}
              </p>
            </div>
            {person ? (
              <OtherMovies
                key={person.id}
                url={url}
                person={person}
                entries={entries}
                onOpenMovie={(movie, entry) => {
                  if (!entry) pendingLog.current = movie;
                  setOpen(false);
                  if (entry) onOpenMovie(movie, entry);
                }}
              />
            ) : (
              <>
                {sync.isPending ? (
                  <p className={styles.quiet} role="status">
                    Loading credits…
                  </p>
                ) : !people?.complete ? (
                  <p className={styles.quiet} role="status">
                    Full credits are unavailable.{" "}
                    <button
                      type="button"
                      className={styles.creditLink}
                      onClick={showCast}
                    >
                      Try again
                    </button>
                  </p>
                ) : !directors.length && !actors.length ? (
                  <p className={styles.quiet}>No cast or directors listed.</p>
                ) : null}
                <CastList
                  members={[...directors, ...actors]}
                  onChoose={setPerson}
                />
              </>
            )}
          </DialogContent>
        </Dialog>
      ) : null}
    </>
  );
}

function CastList({
  members,
  onChoose,
}: {
  members: Person[];
  onChoose: (member: Person) => void;
}) {
  const [filter, setFilter] = useState("");
  const term = filter.trim().toLowerCase();
  const matches = term
    ? members.filter(
        ({ name, character }) =>
          name.toLowerCase().includes(term) ||
          character?.toLowerCase().includes(term)
      )
    : members;
  return (
    <>
      {members.length > 12 ? (
        <input
          className={styles.input}
          type="search"
          aria-label="Filter credits"
          placeholder="Find a name or character"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
        />
      ) : null}
      <div className={styles.creditList} key={term}>
        {term && !matches.length ? (
          <p className={styles.quiet}>No matching credits.</p>
        ) : null}
        {matches.map((member) => (
          <button
            className={styles.searchHit}
            type="button"
            key={`${member.role}-${member.id}`}
            onClick={() => onChoose(member)}
          >
            <span className={styles.creditText}>
              <span className={styles.searchTitle}>{member.name}</span>
              <span className={styles.quiet}>
                {member.role === "director"
                  ? "Director"
                  : member.character || "Actor"}
              </span>
            </span>
            <ChevronRight aria-hidden size={15} />
          </button>
        ))}
      </div>
    </>
  );
}

function OtherMovies({
  url,
  person,
  entries,
  onOpenMovie,
}: {
  url: string;
  person: Person;
  entries: WatchEntry[];
  onOpenMovie: OpenMovie;
}) {
  const [filter, setFilter] = useState("");
  const [limit, setLimit] = useState(PAGE_SIZE);
  const shelf = useMemo(
    () => new Map(entries.map((entry) => [entry.title.id, entry])),
    [entries]
  );
  const query = useQuery({
    ...cache,
    queryKey: ["filmography", url, person.id],
    queryFn: ({ signal }) =>
      watchingFetch<Filmography>(`${url}/${person.id}`, { signal }),
  });
  const films = query.data?.movies ?? [];
  const term = filter.trim().toLowerCase();
  const matches = term
    ? films.filter(({ title }) =>
        [title.title, title.originalTitle, title.year].some((part) =>
          part?.toString().toLowerCase().includes(term)
        )
      )
    : films;

  return (
    <>
      {query.isFetching ? (
        <p className={styles.quiet} role="status">
          Loading movies…
        </p>
      ) : !query.data?.complete || query.isError ? (
        <p className={styles.quiet} role="status">
          {films.length
            ? "Showing movies already in Kamille."
            : "Couldn’t load the full filmography."}{" "}
          <button
            type="button"
            className={styles.creditLink}
            onClick={() => void query.refetch()}
          >
            Try again
          </button>
        </p>
      ) : !films.length ? (
        <p className={styles.quiet}>No other movies listed.</p>
      ) : null}
      {films.length > 8 ? (
        <input
          aria-label="Filter movies"
          type="search"
          placeholder={`Filter ${films.length} movies by title or year`}
          className={styles.input}
          value={filter}
          onChange={(event) => {
            setFilter(event.target.value);
            setLimit(PAGE_SIZE);
          }}
        />
      ) : null}
      <div className={styles.creditList} key={term}>
        {term && !matches.length ? (
          <p className={styles.quiet}>No matching movies.</p>
        ) : null}
        {matches
          .slice(0, limit)
          .map(({ title, acting, directing, character }) => {
            const entry = shelf.get(title.id);
            const parts = [
              directing && "Director",
              acting && (character || "Actor"),
            ].filter(Boolean);
            return (
              <button
                type="button"
                key={title.id}
                className={styles.searchHit}
                onClick={() => onOpenMovie(title, entry)}
              >
                <span className={styles.searchPoster}>
                  {title.posterUrl ? (
                    <img loading="lazy" alt="" src={title.posterUrl} />
                  ) : null}
                </span>
                <span className={styles.creditText}>
                  <span className={styles.searchTitle}>
                    {title.title}{" "}
                    <span className={styles.searchYear}>{title.year}</span>
                  </span>
                  <span className={styles.quiet}>{parts.join(" · ")}</span>
                </span>
                {entry ? (
                  <span className={styles.genre}>
                    {entry.status === "watchlist" ? "Watchlist" : "Watched"}
                  </span>
                ) : null}
                <ChevronRight aria-hidden size={15} />
              </button>
            );
          })}
        {matches.length > limit ? (
          <button
            className={styles.secondaryBtn}
            type="button"
            onClick={() => setLimit((current) => current + PAGE_SIZE)}
          >
            Show more movies
          </button>
        ) : null}
      </div>
    </>
  );
}
