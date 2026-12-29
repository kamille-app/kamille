import { describe, expect, it } from "vitest";
import { parseQuickAdd, tokenKey } from "@/lib/tasks/quick-add";
import { parseRepeat } from "@/lib/tasks/recurrence";

// A Tuesday.
const TODAY = "2026-12-15";
const projects = [
  { id: "inbox", name: "Inbox" },
  { id: "chores", name: "Chores" },
  { id: "grocery", name: "Grocery List" },
  { id: "work", name: "Work" },
];
const labels = [{ name: "Bills" }, { name: "errand" }];

function parse(text: string, dismissed?: Set<string>) {
  return parseQuickAdd(text, { today: TODAY, projects, labels, dismissed });
}

describe("parseQuickAdd", () => {
  it("reads every part of a full quick add", () => {
    const result = parse("Pay rent tomorrow 9am #Chores @bills p2 every month");
    expect(result.content).toBe("Pay rent");
    expect(result.projectId).toBe("chores");
    expect(result.labels).toEqual(["Bills"]);
    expect(result.priority).toBe(3);
    expect(result.due).toEqual({
      date: "2026-12-16",
      time: "09:00",
      string: "every month at 9am starting dec 16",
    });
    expect(result.tokens.map((token) => [token.kind, token.text])).toEqual([
      ["date", "tomorrow 9am"],
      ["project", "#Chores"],
      ["label", "@bills"],
      ["priority", "p2"],
      ["repeat", "every month"],
    ]);
  });

  it("leaves plain names alone", () => {
    for (const text of [
      "Weekly review",
      "Pack for 3 days",
      "Buy 2 lemons",
      "Walk in the sun",
      "Call tom about the may trip",
      "Email p5 team",
    ]) {
      const result = parse(text);
      expect(result.content).toBe(text);
      expect(result.tokens).toEqual([]);
      expect(result.due).toBeNull();
    }
  });

  it("reads dates with and without times", () => {
    expect(parse("Call mom friday").due).toEqual({
      date: "2026-12-18",
      time: null,
      string: null,
    });
    expect(parse("Call mom fri at 5pm").due).toEqual({
      date: "2026-12-18",
      time: "17:00",
      string: null,
    });
    expect(parse("Call mom 9:30am next monday").due).toEqual({
      date: "2026-12-21",
      time: "09:30",
      string: null,
    });
    expect(parse("Dentist dec 20").due?.date).toBe("2026-12-20");
    expect(parse("Dentist in 3 days").due?.date).toBe("2026-12-18");
    expect(parse("Clean up this weekend").due?.date).toBe("2026-12-19");
  });

  it("puts a time with no day on today", () => {
    const result = parse("Stand-up 5pm");
    expect(result.content).toBe("Stand-up");
    expect(result.due).toEqual({ date: TODAY, time: "17:00", string: null });
    expect(parse("Lunch at noon").due?.time).toBe("12:00");
    // A bare number is only a time after "at".
    expect(parse("Read chapter 9").due).toBeNull();
    expect(parse("Run at 7").due?.time).toBe("07:00");
  });

  it("keeps only the last date, like Todoist", () => {
    const result = parse("Pay rent tomorrow then friday");
    expect(result.due?.date).toBe("2026-12-18");
    expect(result.content).toBe("Pay rent tomorrow then");
    expect(result.tokens.map((token) => token.text)).toEqual(["friday"]);
  });

  it("reads repeat rules and their first date", () => {
    expect(parse("Water plants every day").due).toEqual({
      date: TODAY,
      time: null,
      string: "every day",
    });
    expect(parse("Gym every monday at 7am").due).toEqual({
      date: "2026-12-21",
      time: "07:00",
      string: "every monday at 7am",
    });
    expect(parse("Report every month starting jan 5").due?.date).toBe(
      "2027-01-05"
    );
  });

  it("writes a start date into the repeat so Todoist reads the same first date", () => {
    const result = parse("Pay rent dec 28 every month");
    expect(result.due).toEqual({
      date: "2026-12-28",
      time: null,
      string: "every month starting dec 28",
    });
    const rule = parseRepeat(result.due?.string);
    expect(rule.recurring && rule.rule?.start).toBeTruthy();
    // A start later than next year's same day keeps its year.
    expect(parse("Renew every year 2027-12-20").due?.string).toBe(
      "every year starting dec 20 2027"
    );
  });

  it("matches project names with spaces and picks the longest", () => {
    const result = parse("Milk #grocery list tomorrow");
    expect(result.projectId).toBe("grocery");
    expect(result.content).toBe("Milk");
    // An unknown project stays in the name.
    expect(parse("Plan #Holidays").projectId).toBeNull();
    expect(parse("Plan #Holidays").content).toBe("Plan #Holidays");
  });

  it("keeps new labels as typed and drops repeats", () => {
    const result = parse("Mail it @errand @Errand @post-office");
    expect(result.labels).toEqual(["errand", "post-office"]);
    expect(result.content).toBe("Mail it");
  });

  it("maps p1 to the most urgent priority", () => {
    expect(parse("Fix leak p1").priority).toBe(4);
    expect(parse("Fix leak P4").priority).toBe(1);
  });

  it("turns a dismissed part back into text", () => {
    const first = parse("Read Tomorrow Will Be Different");
    expect(first.due?.date).toBe("2026-12-16");
    const date = first.tokens[0];
    const result = parse(
      "Read Tomorrow Will Be Different",
      new Set([tokenKey(date)])
    );
    expect(result.due).toBeNull();
    expect(result.content).toBe("Read Tomorrow Will Be Different");
  });

  it("ignores a trailing comma after a date", () => {
    const result = parse("Call bank tomorrow, then pay");
    expect(result.due?.date).toBe("2026-12-16");
    expect(result.content).toBe("Call bank, then pay");
  });
});
