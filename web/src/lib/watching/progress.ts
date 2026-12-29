export type ProgressEpisode = {
  id: string;
  seasonNumber: number;
  episodeNumber: number;
  name: string | null;
  airDate: string | null;
  watched: boolean;
};

export type SeasonProgress = {
  seasonNumber: number;
  watched: number;
  aired: number;
};

export type NextEpisode = {
  id: string;
  seasonNumber: number;
  episodeNumber: number;
  name: string | null;
  airDate: string | null;
};

export type UpcomingEpisode = {
  seasonNumber: number;
  episodeNumber: number;
  airDate: string;
};

export type ShowProgress = {
  watched: number;
  aired: number;
  seasons: SeasonProgress[];
  nextEpisode: NextEpisode | null;
  upcomingEpisode: UpcomingEpisode | null;
};

/** Season 0 is specials. They are stored and can be marked, but they are not progress. */
export function isSpecialSeason(seasonNumber: number): boolean {
  return seasonNumber === 0;
}

export function episodeCountsAsAired(
  episode: {
    seasonNumber: number;
    episodeNumber: number;
    airDate: string | null;
  },
  episodes: readonly {
    seasonNumber: number;
    episodeNumber: number;
    airDate: string | null;
  }[],
  today: string,
  showEnded: boolean
): boolean {
  if (episode.airDate != null) {
    return episode.airDate <= today;
  }
  if (showEnded) {
    return true;
  }
  return episodes.some((other) => {
    if (isSpecialSeason(other.seasonNumber)) {
      return false;
    }
    if (other.airDate == null || other.airDate > today) {
      return false;
    }
    if (other.seasonNumber !== episode.seasonNumber) {
      return other.seasonNumber > episode.seasonNumber;
    }
    return other.episodeNumber > episode.episodeNumber;
  });
}

export function isAired(airDate: string | null, today: string): boolean {
  return episodeCountsAsAired(
    { seasonNumber: 1, episodeNumber: 1, airDate },
    [],
    today,
    false
  );
}

/**
 * Progress is watched / aired for non-special episodes. The next episode is
 * the first aired, non-special episode that is not watched yet.
 */
export function showProgress(
  episodes: readonly ProgressEpisode[],
  today: string,
  showEnded = false
): ShowProgress {
  const countable = episodes.filter(
    (episode) => !isSpecialSeason(episode.seasonNumber)
  );
  const bySeason = new Map<number, SeasonProgress>();
  for (const episode of countable) {
    const row = bySeason.get(episode.seasonNumber) ?? {
      seasonNumber: episode.seasonNumber,
      watched: 0,
      aired: 0,
    };
    if (episodeCountsAsAired(episode, episodes, today, showEnded)) {
      row.aired += 1;
      if (episode.watched) {
        row.watched += 1;
      }
    }
    bySeason.set(episode.seasonNumber, row);
  }
  const seasons = [...bySeason.values()].sort(
    (left, right) => left.seasonNumber - right.seasonNumber
  );
  const watched = seasons.reduce((sum, season) => sum + season.watched, 0);
  const aired = seasons.reduce((sum, season) => sum + season.aired, 0);
  const next = countable
    .filter(
      (episode) =>
        episodeCountsAsAired(episode, episodes, today, showEnded) &&
        !episode.watched
    )
    .sort(
      (left, right) =>
        left.seasonNumber - right.seasonNumber ||
        left.episodeNumber - right.episodeNumber
    )[0];
  const upcoming = countable
    .filter((episode) => episode.airDate != null && episode.airDate > today)
    .sort(
      (left, right) =>
        left.seasonNumber - right.seasonNumber ||
        left.episodeNumber - right.episodeNumber
    )[0];
  return {
    watched,
    aired,
    seasons,
    nextEpisode: next
      ? {
          id: next.id,
          seasonNumber: next.seasonNumber,
          episodeNumber: next.episodeNumber,
          name: next.name,
          airDate: next.airDate,
        }
      : null,
    upcomingEpisode:
      upcoming?.airDate != null
        ? {
            seasonNumber: upcoming.seasonNumber,
            episodeNumber: upcoming.episodeNumber,
            airDate: upcoming.airDate,
          }
        : null,
  };
}

export type ShelfStatus =
  "watchlist" | "watching" | "finished" | "paused" | "dropped";

/**
 * The first watched episode takes a show off the watchlist. A show that has
 * ended becomes finished once every aired, non-special episode is watched.
 * Dropped stays dropped. Pausing is left alone until the show is complete.
 */
export function statusAfterEpisodeChange(input: {
  status: ShelfStatus;
  anyWatched: boolean;
  progress: ShowProgress;
  showEnded: boolean;
}): ShelfStatus {
  const complete =
    input.showEnded &&
    input.progress.aired > 0 &&
    input.progress.watched === input.progress.aired;
  if (complete && input.status !== "dropped") {
    return "finished";
  }
  if (input.status === "finished" && !complete) {
    return "watching";
  }
  if (input.status === "watchlist" && input.anyWatched) {
    return "watching";
  }
  return input.status;
}
