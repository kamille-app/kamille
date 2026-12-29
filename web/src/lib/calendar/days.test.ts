import { describe, expect, it } from "vitest";
import { eventsByDay } from "./days";
import type { CalendarEventsView, CalendarEventView } from "./types";

const NEW_YORK = "America/New_York";

function base(id: string) {
  return {
    id,
    calendarId: "main",
    title: id,
    location: null,
    busy: true,
    status: "confirmed",
    responseStatus: null,
    url: `https://calendar.google.com/event?eid=${id}`,
  };
}

function timed(
  id: string,
  startsAt: string,
  endsAt: string
): CalendarEventView {
  return { ...base(id), allDay: false, startsAt, endsAt };
}

function dated(
  id: string,
  firstDay: string,
  lastDay = firstDay
): CalendarEventView {
  return { ...base(id), allDay: true, firstDay, lastDay };
}

function view(
  events: CalendarEventView[],
  overrides: Partial<CalendarEventsView> = {}
): CalendarEventsView {
  return {
    from: "2026-12-01",
    to: "2026-12-31",
    timeZone: NEW_YORK,
    lastSyncedAt: null,
    calendars: [{ id: "main", name: "Main", color: "#4285f4" }],
    events,
    ...overrides,
  };
}

/** Day → "title time" lines, to compare in one go. */
function lines(input: CalendarEventsView): Record<string, string[]> {
  return Object.fromEntries(
    [...eventsByDay(input)].map(([day, events]) => [
      day,
      events.map((event) => `${event.title} | ${event.time}`),
    ])
  );
}

describe("eventsByDay", () => {
  it("puts a timed event on the day it starts in the zone, not in UTC", () => {
    // 01:30 UTC on the 12th is still the evening of the 11th in New York.
    const event = timed(
      "Call",
      "2026-12-12T01:30:00.000Z",
      "2026-12-12T02:00:00.000Z"
    );
    expect(lines(view([event]))).toEqual({
      "2026-12-11": ["Call | 8:30 PM – 9 PM"],
    });
    expect(lines(view([event], { timeZone: "Asia/Tokyo" }))).toEqual({
      "2026-12-12": ["Call | 10:30 AM – 11 AM"],
    });
  });

  it("goes by the dates of an all-day event, in any zone", () => {
    for (const timeZone of [NEW_YORK, "Pacific/Kiritimati", "Pacific/Niue"]) {
      expect(
        lines(view([dated("Holiday", "2026-12-24")], { timeZone }))
      ).toEqual({ "2026-12-24": ["Holiday | All day"] });
    }
  });

  it("shows an event of several days on each of them", () => {
    expect(lines(view([dated("Trip", "2026-12-30", "2027-01-02")]))).toEqual({
      "2026-12-30": ["Trip | All day"],
      "2026-12-31": ["Trip | All day"],
    });
    expect(lines(view([dated("Trip", "2026-11-28", "2026-12-02")]))).toEqual({
      "2026-12-01": ["Trip | All day"],
      "2026-12-02": ["Trip | All day"],
    });
  });

  it("shows an event that crosses midnight on both days", () => {
    const days = eventsByDay(
      view([
        timed("Party", "2026-12-12T04:00:00.000Z", "2026-12-12T07:00:00.000Z"),
      ])
    );
    expect(days.get("2026-12-11")).toMatchObject([
      { start: "11 PM", time: "11 PM – 2 AM", allDay: false },
    ]);
    expect(days.get("2026-12-12")).toMatchObject([
      { start: "Until 2 AM", time: "Until 2 AM", allDay: false },
    ]);
  });

  it("leaves an event that ends at midnight off the next day", () => {
    expect(
      lines(
        view([
          timed("Late", "2026-12-12T03:00:00.000Z", "2026-12-12T05:00:00.000Z"),
        ])
      )
    ).toEqual({ "2026-12-11": ["Late | 10 PM – 12 AM"] });
  });

  it("keeps an event with no length on its own day", () => {
    const midnight = "2026-12-12T05:00:00.000Z";
    expect(lines(view([timed("Reminder", midnight, midnight)]))).toEqual({
      "2026-12-12": ["Reminder | 12 AM"],
    });
  });

  it("calls the days a long timed event fills all day", () => {
    expect(
      lines(
        view([
          // Friday 9 AM to Sunday 5 PM.
          timed("Camp", "2026-12-11T14:00:00.000Z", "2026-12-13T22:00:00.000Z"),
        ])
      )
    ).toEqual({
      "2026-12-11": ["Camp | From 9 AM"],
      "2026-12-12": ["Camp | All day"],
      "2026-12-13": ["Camp | Until 5 PM"],
    });
    // A day and a half: "9 AM – 5 PM" would read as one day.
    expect(
      lines(
        view([
          timed(
            "Shift",
            "2026-12-11T14:00:00.000Z",
            "2026-12-12T22:00:00.000Z"
          ),
        ])
      )["2026-12-11"]
    ).toEqual(["Shift | From 9 AM"]);
  });

  it("orders all-day events first, then by start", () => {
    const days = eventsByDay(
      view([
        timed("Lunch", "2026-12-11T17:00:00.000Z", "2026-12-11T18:00:00.000Z"),
        timed("Party", "2026-12-11T04:00:00.000Z", "2026-12-11T07:00:00.000Z"),
        timed("Run", "2026-12-11T12:00:00.000Z", "2026-12-11T13:00:00.000Z"),
        dated("Birthday", "2026-12-11"),
        dated("Trip", "2026-12-09", "2026-12-12"),
        // Midnight to midnight, though Google has it as a timed event.
        timed("Fast", "2026-12-11T05:00:00.000Z", "2026-12-12T05:00:00.000Z"),
      ])
    );
    expect(days.get("2026-12-11")?.map((event) => event.title)).toEqual([
      "Trip",
      "Birthday",
      "Fast",
      "Party",
      "Run",
      "Lunch",
    ]);
    expect(days.get("2026-12-12")?.map((event) => event.title)).toEqual([
      "Trip",
    ]);
  });

  describe("when the clocks change", () => {
    const spring = { from: "2027-03-01", to: "2027-03-31" };
    const autumn = { from: "2026-10-25", to: "2026-11-10" };

    it("fills a 23-hour day and stops at its end", () => {
      // March 14, 2027: midnight EST (05:00Z) to midnight EDT (04:00Z).
      expect(
        lines(
          view(
            [
              timed(
                "Whole",
                "2027-03-14T05:00:00.000Z",
                "2027-03-15T04:00:00.000Z"
              ),
              timed(
                "Night",
                "2027-03-14T04:00:00.000Z",
                "2027-03-14T07:30:00.000Z"
              ),
            ],
            spring
          )
        )
      ).toEqual({
        "2027-03-13": ["Night | 11 PM – 3:30 AM"],
        "2027-03-14": ["Whole | All day", "Night | Until 3:30 AM"],
      });
    });

    it("fills a 25-hour day and stops at its end", () => {
      // November 1, 2026: midnight EDT (04:00Z) to midnight EST (05:00Z).
      const whole = timed(
        "Whole",
        "2026-11-01T04:00:00.000Z",
        "2026-11-02T05:00:00.000Z"
      );
      expect(lines(view([whole], autumn))).toEqual({
        "2026-11-01": ["Whole | All day"],
      });
      // An hour short of the end is not the whole day.
      const most = timed(
        "Most",
        "2026-11-01T04:00:00.000Z",
        "2026-11-02T04:00:00.000Z"
      );
      expect(Object.keys(lines(view([most], autumn)))).toEqual(["2026-11-01"]);
      expect(
        eventsByDay(view([most], autumn)).get("2026-11-01")?.[0].allDay
      ).toBe(false);
    });

    it("keeps a multi-day all-day event on each date once", () => {
      expect(
        Object.keys(
          lines(view([dated("Trip", "2026-10-31", "2026-11-02")], autumn))
        )
      ).toEqual(["2026-10-31", "2026-11-01", "2026-11-02"]);
    });

    it("handles a zone whose clocks change at midnight", () => {
      // Santiago has no 00:00 on September 6, 2026: the day starts at 01:00.
      expect(
        lines(
          view(
            [
              timed(
                "Whole",
                "2026-09-06T04:00:00.000Z",
                "2026-09-07T03:00:00.000Z"
              ),
            ],
            {
              from: "2026-09-01",
              to: "2026-09-30",
              timeZone: "America/Santiago",
            }
          )
        )
      ).toEqual({ "2026-09-06": ["Whole | All day"] });
    });
  });

  it("names an event without a title, and carries the calendar's colour", () => {
    const event = dated("x", "2026-12-11");
    const days = eventsByDay(
      view([
        { ...event, id: "a", title: null },
        { ...event, id: "b", title: null, busy: false, calendarId: "gone" },
      ])
    );
    expect(days.get("2026-12-11")).toMatchObject([
      { title: "Busy", color: "#4285f4" },
      { title: "(No title)", color: null },
    ]);
  });
});
