import type { LucideIcon } from "lucide-react";

/** Shared entries for the side menu and its search box. */

export type SectionEntry = {
  /** Element id on the page that the search result scrolls to. */
  anchor: string;
  label: string;
  description?: string;
  keywords?: string[];
  /** Only on the page of an account that has a password. */
  needsPassword?: boolean;
};

export type SectionPage = {
  id: string;
  label: string;
  description: string;
  to: string;
  icon: LucideIcon;
  /** True for a page that lives outside this layout. */
  external?: boolean;
  entries: SectionEntry[];
};

export type SectionGroup = {
  id: string;
  label: string;
  pages: SectionPage[];
};

export type SectionSearchResult = {
  page: SectionPage;
  entry: SectionEntry;
};

/** The page in this index that a path belongs to, if any. */
export function pageForPath(
  path: string,
  pages: SectionPage[]
): SectionPage | undefined {
  return pages.find(
    (page) => path === page.to || path.startsWith(`${page.to}/`)
  );
}

function normalize(text: string): string {
  return text.toLowerCase().normalize("NFKD").replace(/\s+/g, " ").trim();
}

/**
 * Finds entries whose label, description, keywords or page name match
 * every word of the query. Label matches come first.
 */
export function searchSections(
  query: string,
  groups: SectionGroup[]
): SectionSearchResult[] {
  const words = normalize(query).split(" ").filter(Boolean);
  if (words.length === 0) {
    return [];
  }

  const scored: { result: SectionSearchResult; score: number }[] = [];
  let order = 0;
  for (const group of groups) {
    for (const page of group.pages) {
      for (const entry of page.entries) {
        const label = normalize(entry.label);
        const haystack = normalize(
          [
            entry.label,
            entry.description ?? "",
            ...(entry.keywords ?? []),
            page.label,
            group.label,
          ].join(" ")
        );
        if (!words.every((word) => haystack.includes(word))) {
          order += 1;
          continue;
        }
        let score = order;
        if (label.startsWith(words[0])) {
          score -= 20_000;
        } else if (words.every((word) => label.includes(word))) {
          score -= 10_000;
        }
        scored.push({ result: { page, entry }, score });
        order += 1;
      }
    }
  }

  return scored.sort((a, b) => a.score - b.score).map((item) => item.result);
}
