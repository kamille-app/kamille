/**
 * One of the two parts of the streak and goals card. The container is the row
 * at the top of the Dashboard: below `@4xl` the card is above Today and a part
 * is a slim bar. From there it is a narrow column beside Today, as high as
 * Today is, and the parts share the height that is left over. Each adds its
 * own least height, which it also has while it loads.
 */
export const PROGRESS_ROW =
  "grid w-full min-w-0 content-center items-center gap-x-3 gap-y-1.5 px-4 py-2.5 first:rounded-t-[inherit] last:rounded-b-[inherit] @4xl:content-between @4xl:gap-y-2.5 @4xl:py-3";

/** For a row that opens something. The ring is inside, clear of the other. */
export const PROGRESS_ROW_BUTTON =
  "text-left outline-none transition-colors hover:bg-accent/40 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset";
