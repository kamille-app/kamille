/** The services whose export the Books page imports. The browser reads this. */
import type { ReadingStatus } from "@/lib/reading/constants";

export const BOOK_IMPORT_SOURCES = ["goodreads", "storygraph"] as const;

/** Kept with an import, and with each shelf entry that it creates. */
export type BookImportSource = (typeof BOOK_IMPORT_SOURCES)[number];

export const BOOK_IMPORT_NAMES: Record<BookImportSource, string> = {
  goodreads: "Goodreads",
  storygraph: "StoryGraph",
};

export function isBookImportSource(value: unknown): value is BookImportSource {
  return (BOOK_IMPORT_SOURCES as readonly unknown[]).includes(value);
}

/** Read Status in a StoryGraph export. Kamille has a shelf for each. */
export const STORYGRAPH_STATUSES: Record<string, ReadingStatus> = {
  read: "read",
  "currently-reading": "currently_reading",
  "to-read": "want_to_read",
  paused: "paused",
  "did-not-finish": "did_not_finish",
};
