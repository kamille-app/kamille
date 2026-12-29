import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { useRef } from "react";
import { BooksRouteView } from "@/components/books/BooksRouteView";
import { booksDetailSearch } from "@/components/books/model";
import { isShelf, type ShelfId } from "@/components/books/shelves";

const BOOK_ID =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

type BooksSearch = {
  shelf?: ShelfId;
  book?: string;
  detail?: "open";
};

export function validateBooksSearch(
  search: Record<string, unknown>
): BooksSearch {
  const book =
    typeof search.book === "string" && BOOK_ID.test(search.book)
      ? search.book
      : undefined;
  return {
    shelf:
      typeof search.shelf === "string" && isShelf(search.shelf)
        ? search.shelf
        : undefined,
    ...(book ? { book } : {}),
    ...(search.detail === "open" ? { detail: "open" as const } : {}),
  };
}

export const Route = createFileRoute("/dashboard/books")({
  validateSearch: validateBooksSearch,
  component: BooksRoute,
});

function BooksRoute() {
  const search = Route.useSearch();
  const navigate = useNavigate();
  const pushedDetail = useRef(false);
  const detailFromRoute = search.detail === "open";
  return (
    <BooksRouteView
      book={search.book}
      detailFromRoute={detailFromRoute}
      onDetailRoute={(open) => {
        if (open) {
          // Already open means the book moved to another shelf.
          if (!detailFromRoute) {
            pushedDetail.current = true;
          }
          void navigate({
            ...booksDetailSearch(open.shelf, open.book),
            replace: detailFromRoute,
          });
          return;
        }
        if (pushedDetail.current) {
          pushedDetail.current = false;
          window.history.back();
          return;
        }
        if (detailFromRoute) {
          void navigate({
            to: "/dashboard/books",
            replace: true,
            search: { shelf: search.shelf },
          });
        }
      }}
      onNavigate={(location) => {
        void navigate(location);
      }}
      onOpenBook={(shelf, book) => {
        void navigate(
          detailFromRoute
            ? { ...booksDetailSearch(shelf, book), replace: true }
            : { to: "/dashboard/books", search: { shelf, book } }
        );
      }}
      shelf={search.shelf}
    />
  );
}
