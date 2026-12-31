import type { ReactNode } from "react";

/** One toy on the board: the area's name, something to try, and what the app does. */
export function Tile({
  id,
  title,
  aside,
  note,
  scene,
  children,
}: {
  /** Also the tile's place in the grid, see `board.css`. */
  id: string;
  title: string;
  aside?: ReactNode;
  note: ReactNode;
  /** Drawn behind the content. */
  scene?: ReactNode;
  children: ReactNode;
}) {
  return (
    <article aria-labelledby={`tile-${id}`} className="tile" data-tile={id}>
      {scene}
      <header>
        <h3 id={`tile-${id}`}>{title}</h3>
        {aside}
      </header>
      <div className="tile-body">{children}</div>
      <p className="tile-note">{note}</p>
    </article>
  );
}
