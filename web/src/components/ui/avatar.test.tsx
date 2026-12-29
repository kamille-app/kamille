import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Avatar, AvatarFallback, AvatarImage } from "./avatar";

function openingTag(html: string, slot: string): string {
  const match = html.match(new RegExp(`<[^>]*data-slot="${slot}"[^>]*>`));
  if (!match) {
    throw new Error(`missing data-slot="${slot}"`);
  }
  return match[0];
}

describe("Avatar", () => {
  it("is a circle by default, including the initials fallback", () => {
    const html = renderToStaticMarkup(
      <Avatar>
        <AvatarImage alt="Ada Lovelace" src="https://example.com/ada.png" />
        <AvatarFallback>AL</AvatarFallback>
      </Avatar>
    );

    const root = openingTag(html, "avatar");
    expect(root).toContain("rounded-full");
    expect(root).toContain("overflow-hidden");
    expect(html).toContain('data-slot="avatar-fallback"');
    expect(html).toContain(">AL<");
  });
});
