import { render } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { LANDING_TITLE } from "@/lib/document-title";
import { DocumentTitle } from "./DocumentTitle";

describe("DocumentTitle", () => {
  it("sets the tab title and replaces it when the page changes", () => {
    const { rerender } = render(<DocumentTitle parts={["Today", "Tasks"]} />);
    expect(document.title).toBe("Today · Tasks · Kamille");

    rerender(<DocumentTitle parts={["Inbox", "Tasks"]} />);
    expect(document.title).toBe("Inbox · Tasks · Kamille");

    rerender(<DocumentTitle title={LANDING_TITLE} />);
    expect(document.title).toBe("Kamille — Life, in context.");
  });
});
