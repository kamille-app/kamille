import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { draftFromLink } from "./import-draft";
import { RecipeForm } from "./RecipeForm";

vi.mock("@tanstack/react-router", async (original) => ({
  ...(await original<object>()),
  useNavigate: () => () => {},
  Link: () => null,
}));

beforeEach(() => {
  vi.stubGlobal("fetch", async () =>
    Response.json({ error: "" }, { status: 503 })
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

it("names the characters that a page lost, until they are corrected", () => {
  const draft = {
    ...draftFromLink("https://recipes.example.test/soup"),
    name: "Cr\ufffdme",
    steps: ["Mix."],
  };
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecipeForm draft={draft} />
    </QueryClientProvider>
  );
  expect(
    screen.getByText(/a “�” now, in the name. Correct them before you save/)
  ).toBeInTheDocument();
  const name = screen.getByLabelText("Name");
  // Half of an emoji, as a paste can leave it, would be saved as one.
  fireEvent.change(name, { target: { value: `Soup ${"🍲".slice(0, 1)}` } });
  expect(screen.getByText(/now, in the name/)).toBeInTheDocument();
  fireEvent.change(name, { target: { value: "Crème 🍲" } });
  expect(screen.queryByText(/Correct them/)).toBeNull();
});
