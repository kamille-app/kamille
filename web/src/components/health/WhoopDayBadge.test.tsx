import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { WhoopDayBadge } from "./WhoopDayBadge";

describe("WhoopDayBadge", () => {
  it("shows steps next to recovery and strain when given", () => {
    render(<WhoopDayBadge recoveryScore={72} stepCount={8234} strain={14.2} />);
    const badge = screen.getByTitle(/Recovery 72/);
    expect(badge).toHaveTextContent("Steps");
    expect(badge.getAttribute("aria-label")).toMatch(/Steps 8.?234$/);
  });

  it("shows a day that only has steps", () => {
    render(
      <WhoopDayBadge recoveryScore={null} stepCount={3120} strain={null} />
    );
    expect(screen.getByTitle(/^Steps 3.?120$/)).toBeInTheDocument();
  });

  it("leaves steps out when there are none", () => {
    render(<WhoopDayBadge recoveryScore={72} strain={14.2} />);
    expect(screen.getByTitle("Recovery 72, Strain 14.2")).toBeInTheDocument();
  });

  it("renders nothing without any Whoop numbers", () => {
    const { container } = render(
      <WhoopDayBadge recoveryScore={null} stepCount={null} strain={null} />
    );
    expect(container).toBeEmptyDOMElement();
  });
});
