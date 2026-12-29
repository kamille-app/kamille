import { BooksPage, type BooksPageProps } from "@/components/books/BooksPage";
import { booksShelfSearch } from "@/components/books/model";
import { type ShelfId } from "@/components/books/shelves";

export function BooksRouteView({
  shelf,
  book,
  detailFromRoute,
  onDetailRoute,
  onNavigate,
  onOpenBook,
}: {
  shelf?: ShelfId;
  book?: string;
  detailFromRoute?: boolean;
  onDetailRoute?: BooksPageProps["onDetailRoute"];
  onNavigate: (location: ReturnType<typeof booksShelfSearch>) => void;
  onOpenBook?: (shelf: ShelfId, book: string) => void;
}) {
  return (
    <BooksPage
      bookId={book}
      detailFromRoute={detailFromRoute}
      onDetailRoute={onDetailRoute}
      onOpenBook={onOpenBook}
      onShelfChange={(next) => onNavigate(booksShelfSearch(next))}
      shelf={shelf ?? "currently_reading"}
    />
  );
}
