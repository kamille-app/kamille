/** Kept apart from `model.ts`, so the address can be checked without it. */
export const SHELVES = [
  {
    id: "currently_reading",
    label: "Currently reading",
    dot: "bg-primary",
  },
  {
    id: "want_to_read",
    label: "Want to read",
    dot: "bg-muted-foreground",
  },
  {
    id: "read",
    label: "Read",
    dot: "bg-chart-2",
  },
  {
    id: "paused",
    label: "Paused",
    dot: "bg-chart-3",
  },
  {
    id: "did_not_finish",
    label: "Did not finish",
    dot: "bg-destructive",
  },
] as const;

export type ShelfId = (typeof SHELVES)[number]["id"];

export function isShelf(status: string): status is ShelfId {
  return SHELVES.some((shelf) => shelf.id === status);
}
