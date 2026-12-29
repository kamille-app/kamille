import { expect, it } from "vitest";
import { foldedWords, foldText, matchesWords } from "./fold";

it("ignores case, accents and extra spaces", () => {
  expect(foldText("  Sigur   Rós ")).toBe("sigur ros");
  expect(foldText("BEYONCÉ")).toBe("beyonce");
  expect(foldText("Straße")).toBe("strasse");
  expect(foldText("Ｂｊöｒｋ")).toBe("bjork");
});

it("folds letters that have no accent to strip", () => {
  expect(foldText("MØ")).toBe("mo");
  expect(foldText("Mø")).toBe("mo");
  expect(foldText("Æther Œuvre")).toBe("aether oeuvre");
  expect(foldText("Łódź")).toBe("lodz");
  expect(foldText("Đorđe")).toBe("dorde");
  expect(foldText("Guðmundsdóttir")).toBe("gudmundsdottir");
  expect(foldText("Þórir")).toBe("thorir");
  expect(foldText("Işık")).toBe("isik");
  expect(foldText("İstanbul")).toBe("istanbul");
  expect(
    matchesWords(foldText("MØ — Final Song"), foldedWords("mo final"))
  ).toBe(true);
});

it("matches only when every word appears", () => {
  const haystack = foldText("Jóga — Björk · Homogenic");
  expect(matchesWords(haystack, foldedWords("bjork joga"))).toBe(true);
  expect(matchesWords(haystack, foldedWords("bjork vespertine"))).toBe(false);
  expect(foldedWords("   ")).toEqual([]);
  expect(matchesWords(haystack, [])).toBe(false);
});
