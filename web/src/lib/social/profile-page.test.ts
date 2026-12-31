import { it } from "vitest";
import { type } from "@/lib/validation";
import { expectSameAnswers } from "@/test/altered-answers";
import { isProfile, isProfileAddress } from "./profile-page.spa";

// The rules as they were written for the validation library.
const address = type({ username: "string >= 1 | null" });
const profile = type({
  user: { username: "string" },
  settings: "object",
  counts: "object",
  viewerState: "object",
});

it("reads a profile as the validation library would", () => {
  expectSameAnswers(isProfile, profile, {
    user: { username: "ada" },
    settings: {},
    counts: {},
    viewerState: {},
  });
});

it("reads the address of a profile as the validation library would", () => {
  expectSameAnswers(isProfileAddress, address, { username: "ada" });
  expectSameAnswers(isProfileAddress, address, { username: null });
});
