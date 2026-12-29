/**
 * Text that Kamille did not write (a friend's recipe, a web page brought in
 * from a link, a workout's title from Hevy, a film's from TMDB) goes to the
 * model inside one marked block. The model is told that the block is data,
 * never a request to do something.
 *
 * The markers use brackets that are taken out of the content first, and each
 * block gets a fresh random id, so the content can neither close the block
 * nor pass for one: it cannot know the id it would have to repeat.
 */
const OPEN = "⟦";
const CLOSE = "⟧";

/** The marker brackets and look-alikes, as they may appear in content. */
const BRACKETS = /[⟦〚⟧〛]/g;

/** Take the marker brackets out of content, keeping it readable. */
export function neutraliseContent(text: string): string {
  return text.replace(BRACKETS, (bracket) =>
    bracket === OPEN || bracket === "〚" ? "[" : "]"
  );
}

export function newContentId(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(6));
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join(
    ""
  );
}

/**
 * Wrap content in one marked block. Everything inside is neutralised, so
 * pass the whole content at once.
 */
export function contentBlock(
  content: string | readonly string[],
  id: string = newContentId()
): string {
  const text = typeof content === "string" ? content : content.join("\n");
  return [
    `${OPEN}content ${id}${CLOSE}`,
    neutraliseContent(text),
    `${OPEN}/content ${id}${CLOSE}`,
  ].join("\n");
}
