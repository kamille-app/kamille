import type { DashboardMedia } from "@/lib/dashboard/media-view";

/** The design sample, frozen at a clock so the relative labels stay put. */
export const DESIGN_NOW = new Date("2026-12-13T20:00:00.000Z");

function ago(now: Date, ms: number): string {
  return new Date(now.getTime() - ms).toISOString();
}

export function designMedia(now: Date = DESIGN_NOW): DashboardMedia {
  return {
    syncedAt: ago(now, 4 * 60_000),
    hardcover: true,
    music: {
      recent: [
        {
          id: "kerala",
          name: "Kerala",
          artists: "Bonobo",
          imageUrl: "/assets/sample-tide.svg",
          url: "https://open.spotify.com/track/kerala",
          playedAt: ago(now, 18 * 60_000),
        },
        {
          id: "lush",
          name: "Lush",
          artists: "Four Tet",
          imageUrl: "/assets/sample-petals.svg",
          url: "https://open.spotify.com/track/lush",
          playedAt: ago(now, 60 * 60_000),
        },
        {
          id: "time",
          name: "Time (You and I)",
          artists: "Khruangbin",
          imageUrl: "/assets/sample-tempo.svg",
          url: "https://open.spotify.com/track/time",
          playedAt: ago(now, 3 * 60 * 60_000),
        },
      ],
      topArtists: [
        {
          id: "bonobo",
          name: "Bonobo",
          imageUrl: "/assets/sample-dawn.svg",
          genre: "Downtempo",
          url: "https://open.spotify.com/artist/bonobo",
        },
        {
          id: "four-tet",
          name: "Four Tet",
          imageUrl: "/assets/sample-pulse.svg",
          genre: "Electronic",
          url: "https://open.spotify.com/artist/four-tet",
        },
        {
          id: "khruangbin",
          name: "Khruangbin",
          imageUrl: "/assets/sample-chord.svg",
          genre: "Psychedelic Soul",
          url: "https://open.spotify.com/artist/khruangbin",
        },
      ],
      topTracks: [
        {
          id: "kerala-top",
          name: "Kerala",
          artists: "Bonobo",
          imageUrl: "/assets/sample-tide.svg",
          url: "https://open.spotify.com/track/kerala-top",
        },
        {
          id: "2017",
          name: "Two Thousand and Seventeen",
          artists: "Four Tet",
          imageUrl: "/assets/sample-petals.svg",
          url: "https://open.spotify.com/track/2017",
        },
        {
          id: "gloves",
          name: "White Gloves",
          artists: "Khruangbin",
          imageUrl: "/assets/sample-tempo.svg",
          url: "https://open.spotify.com/track/gloves",
        },
      ],
    },
    books: {
      reading: [
        {
          id: "left-hand",
          title: "The Left Hand of Darkness",
          authors: "Ursula K. Le Guin",
          coverUrl: "/assets/sample-ice.svg",
          pageCount: 304,
          progressPages: 196,
          progressPercent: null,
        },
        {
          id: "outlive",
          title: "Outlive: The Science and Art of Longevity",
          authors: "Peter Attia",
          coverUrl: "/assets/sample-sprout.svg",
          pageCount: 496,
          progressPages: 312,
          progressPercent: null,
        },
      ],
      finished: [
        {
          id: "exhalation",
          title: "Exhalation",
          authors: "Ted Chiang",
          coverUrl: "/assets/sample-air.svg",
          finishedOn: "2026-12-06",
          finishPrecision: 1,
          rating: 5,
        },
        {
          id: "hail-mary",
          title: "Project Hail Mary",
          authors: "Andy Weir",
          coverUrl: "/assets/sample-orbit.svg",
          finishedOn: "2026-11-24",
          finishPrecision: 1,
          rating: 4.5,
        },
        {
          id: "sleep",
          title: "Why We Sleep",
          authors: "Matthew Walker",
          coverUrl: "/assets/sample-night.svg",
          finishedOn: "2026-11-11",
          finishPrecision: 1,
          rating: 3.5,
        },
      ],
    },
    watching: {
      films: [
        {
          id: "about-time",
          entryId: "20000000-0000-4000-8000-000000000010",
          title: "About Time",
          year: 2013,
          director: "Richard Curtis",
          posterUrl: "/assets/sample-coast.svg",
          watchedOn: "2026-12-24",
          rewatch: true,
          liked: true,
          rating: 5,
        },
        {
          id: "parasite",
          entryId: "20000000-0000-4000-8000-000000000011",
          title: "Parasite",
          year: 2019,
          director: "Bong Joon-ho",
          posterUrl: "/assets/sample-stairs.svg",
          watchedOn: "2026-11-08",
          rewatch: false,
          liked: true,
          rating: 5,
        },
        {
          id: "spirited-away",
          entryId: "20000000-0000-4000-8000-000000000012",
          title: "Spirited Away",
          year: 2001,
          director: "Hayao Miyazaki",
          posterUrl: "/assets/sample-lanterns.svg",
          watchedOn: "2026-10-31",
          rewatch: false,
          liked: false,
          rating: 5,
        },
      ],
      shows: [
        {
          id: "severance",
          title: "Severance",
          posterUrl: "/assets/sample-corridor.svg",
          caption: "Season 2 · Ep 6 of 10",
          percent: 60,
        },
        {
          id: "the-bear",
          title: "The Bear",
          posterUrl: "/assets/sample-citrus.svg",
          caption: "Season 3 · Ep 5 of 10",
          percent: 50,
        },
        {
          id: "shogun",
          title: "Shōgun",
          posterUrl: "/assets/sample-pines.svg",
          caption: "Season 1 · Ep 8 of 10",
          percent: 80,
        },
      ],
    },
  };
}

export function designMediaSpotifyOnly(now?: Date): DashboardMedia {
  return { ...designMedia(now), books: null, watching: null };
}

export function designMediaBooksOnly(now?: Date): DashboardMedia {
  return { ...designMedia(now), music: null, watching: null };
}

export function designMediaMusicAndBooks(now?: Date): DashboardMedia {
  return { ...designMedia(now), watching: null };
}

export function designMediaWatchingOnly(now?: Date): DashboardMedia {
  return { ...designMedia(now), music: null, books: null };
}
