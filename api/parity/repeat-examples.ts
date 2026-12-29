import {
  firstOccurrence,
  parseRepeat,
  repeatState,
  nextOccurrence,
} from "../../web/src/lib/tasks/recurrence";

for (const start of ["2026-01-31", "2024-02-29", "2027-12-24", "2028-02-27"]) {
  for (const text of [
    "every day",
    "every! 2 weeks",
    "every weekday",
    "every 11 workdays",
    "daily for 3 days",
    "every hour at 11pm",
    "after 5 hours at noon",
    "every 3 weeks on mon, fri",
    "every first monday",
    "every last workday",
    "every last day",
    "every 31st",
    "every 14 jan",
    "every feb 29",
    "every first fri may",
    "every 3rd thursday and last monday",
    "every 4 days until jan 15",
    "monthly",
    "quarterly",
    "every! month",
    "annually",
    "biweekly",
    "every other monday",
    "every year starting 2028-02-29",
  ]) {
    const parsed = parseRepeat(text);
    if (!parsed.recurring || !parsed.rule) throw Error(text);
    const rule = parsed.rule;
    const first = firstOccurrence(rule, start);
    const state = repeatState(rule, first.date);
    let due = first;
    for (let i = 0; i < 4; i++) {
      const today = i === 0 ? "2029-03-03" : due.date;
      const now = "16:13";
      const next = nextOccurrence({ rule, state, due, today, now });
      console.log(
        JSON.stringify({ text, start, first, state, due, today, now, next })
      );
      if (!next) break;
      due = next;
    }
  }
}
