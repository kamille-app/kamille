export type GithubCounts = {
  commits: number;
  prsOpened: number;
  prsMerged: number;
  prsClosed: number;
  reviews: number;
  /** Issue and pull request comments plus inline review comments. */
  comments: number;
  issuesOpened: number;
};

export type GithubDay = GithubCounts & { day: string };

export type GithubRepoSplit = GithubCounts & {
  name: string;
  isPrivate: boolean;
  total: number;
};

export type GithubSyncPhase =
  "backfilling" | "current" | "rate_limited" | "error" | "needs_reconnect";

export type GithubSummary =
  | { configured: false }
  | {
      configured: true;
      connected: false;
      status: string | null;
    }
  | {
      configured: true;
      connected: true;
      status: string;
      login: string | null;
      /** Friends see totals when this is on. Default on. */
      shareTotals: boolean;
      installUrl: string;
      lastSyncedAt: string | null;
      sync: {
        phase: GithubSyncPhase;
        running: boolean;
        message: string | null;
        /** The oldest quarter read so far, while backfilling. */
        reachedQuarter: string | null;
        accountCreatedAt: string | null;
      };
      today: string;
      /** Monday of the current week. */
      weekStart: string;
      totals: { week: GithubCounts; month: GithubCounts; year: GithubCounts };
      /** Days with activity in the last 53 weeks. */
      days: GithubDay[];
      /** Per repository, this calendar year. */
      repos: GithubRepoSplit[];
      years: Array<GithubCounts & { year: number }>;
      recentPullRequests: Array<{
        repo: string;
        number: number;
        title: string | null;
        state: "open" | "merged" | "closed";
        isDraft: boolean;
        openedAt: string;
        mergedAt: string | null;
        closedAt: string | null;
        url: string;
      }>;
      /** Contributions GitHub counts in repositories Kamille cannot read. */
      restrictedCount: number;
    };

export function emptyCounts(): GithubCounts {
  return {
    commits: 0,
    prsOpened: 0,
    prsMerged: 0,
    prsClosed: 0,
    reviews: 0,
    comments: 0,
    issuesOpened: 0,
  };
}
