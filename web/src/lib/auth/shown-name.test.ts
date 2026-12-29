import { expect, it } from "vitest";
import { missingNames, shownName } from "./shown-name";

it("takes the names from the full name only when there are none", () => {
  expect(shownName({ name: " Ana Maria  Silva " })).toEqual({
    firstName: "Ana",
    lastName: "Maria Silva",
  });
  expect(shownName({ name: "Reyes", lastName: "Reyes" })).toEqual({
    firstName: "",
    lastName: "Reyes",
  });
  expect(shownName({ name: "Ana Silva", firstName: "Ana" })).toEqual({
    firstName: "Ana",
    lastName: "",
  });
  expect(shownName({ name: null })).toEqual({ firstName: "", lastName: "" });
});

it("adds only names that are missing altogether", () => {
  expect(missingNames({ name: "Ana Silva" })).toEqual({
    firstName: "Ana",
    lastName: "Silva",
  });
  expect(missingNames({ name: "Ana" })).toEqual({ firstName: "Ana" });
  expect(missingNames({ name: "Reyes", lastName: "Reyes" })).toEqual({});
  expect(missingNames({ name: "" })).toEqual({});
});
