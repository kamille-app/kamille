import { useState } from "react";
import { Button } from "@/components/ui/button";
import { story } from "../sample-week";
import { Tile } from "./Tile";

const PAGES = 432;
const BOOKS = [
  { title: "Pride and Prejudice", shelf: "Currently reading", tall: 94 },
  {
    title: story.book.title,
    shelf: "Read",
    rating: story.book.rating,
    tall: 82,
  },
  { title: "Middlemarch", shelf: "Want to read", tall: 100 },
  { title: "The Time Machine", shelf: "Read", rating: 4, tall: 86 },
  { title: "Moby-Dick", shelf: "Paused", tall: 96 },
  { title: "Walden", shelf: "Want to read", tall: 78 },
];

export function BookTile() {
  const [open, setOpen] = useState(0);
  const [page, setPage] = useState(212);
  const book = BOOKS[open];
  const finished = page === PAGES;
  const percent = Math.round((page / PAGES) * 100);

  return (
    <Tile
      id="books"
      title="Books"
      note="In step with Hardcover, and room for reviews and private notes."
    >
      <div className="book-open">
        <div aria-live="polite">
          <p className="tile-work landing-title">{book.title}</p>
          <p className="book-shelf">
            {open === 0 && finished ? "Read" : book.shelf}
            {book.rating && ` · ${book.rating} of 5 stars`}
          </p>
        </div>
        {open === 0 && (
          <>
            <div
              className="book-progress"
              role="progressbar"
              aria-label="Read so far"
              aria-valuenow={percent}
            >
              <span style={{ width: `${percent}%` }} />
            </div>
            <div className="book-pages">
              <output>
                Page {page} of {PAGES}
              </output>
              <Button
                type="button"
                size="sm"
                variant="secondary"
                onClick={() =>
                  setPage(finished ? 212 : Math.min(PAGES, page + 20))
                }
              >
                {finished ? "Read it again" : "+20 pages"}
              </Button>
            </div>
          </>
        )}
      </div>
      <fieldset className="book-row">
        <legend className="sr-only">Take a book from the shelf</legend>
        {BOOKS.map((item, i) => (
          <label key={item.title} style={{ height: `${item.tall}%` }}>
            <input
              type="radio"
              name="board-book"
              className="sr-only"
              checked={open === i}
              onChange={() => setOpen(i)}
            />
            <span>{item.title}</span>
          </label>
        ))}
      </fieldset>
    </Tile>
  );
}
