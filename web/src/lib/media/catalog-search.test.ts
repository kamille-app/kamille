import { expect, it } from "vitest";
import { hasLocalMatch, shortTitlePrefix } from "./catalog-search";

it("counts distinct title suggestions and widens sparse or ambiguous matches", () => {
  const rows = [["Dune", "Dune"], ["Dune Messiah"], ["Dune II"]];
  const names = (row: string[]) => row;
  expect(hasLocalMatch("du", rows, names)).toBe(false);
  expect(hasLocalMatch("  DUn ", rows, names)).toBe(true);
  expect(hasLocalMatch("dun", rows.slice(0, 2), names)).toBe(false);
  expect(hasLocalMatch("ＵＰ", [["Up"]], names)).toBe(false);
  expect(hasLocalMatch("Dune", [["Dune"]], names)).toBe(false);
  expect(hasLocalMatch("Dune", [["Dune"], ["DUNE"], ["dune"]], names)).toBe(
    false
  );
  expect(hasLocalMatch("Dune", rows, names)).toBe(true);
  expect(hasLocalMatch("", [[""]], names)).toBe(false);
});

it("treats wildcard characters as literals in short prefixes", () => {
  expect(shortTitlePrefix("T%_")).toBe("t\\%\\_%");
  expect(shortTitlePrefix("The")).toBe("the%");
  expect(shortTitlePrefix("12/3")).toBe("12/3%");
  expect(shortTitlePrefix("letter")).toBeNull();
});
