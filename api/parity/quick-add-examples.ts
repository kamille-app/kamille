// Synthetic examples shared with the native mobile preview test.
import { parseQuickAdd } from "../../web/src/lib/tasks/quick-add";
const projects = [
  { id: "list", name: "Grocery List" },
  { id: "work", name: "Work" },
];
const labels = [{ name: "Bills" }];
const inputs = [
  "Pay rent tomorrow 9am #Work @bills p2 every month",
  "Weekly review",
  "Pack for 3 days",
  "Buy 2 lemons",
  "Walk in the sun",
  "Call tom about the may trip",
  "Email p5 team",
  "Call mom friday",
  "Call mom fri at 5pm",
  "Call mom 9:30am next monday",
  "Dentist dec 20",
  "Read chapter 9",
  "Run at 7",
  "Pay rent tomorrow then friday",
  "Water plants every day",
  "Gym every monday at 7am",
  "Report every month starting jan 5",
  "Pay rent dec 28 every month",
  "Renew every year 2027-12-20",
  "Milk #grocery list tomorrow",
  "Plan #Holidays",
  "Mail it @errand @Errand @post-office",
  "Fix leak p1",
  "Fix leak P4",
  "Call bank tomorrow, then pay",
  "🫐 Milk #Grocery List @Bills p1 tomorrow",
  "Buy @home #work every! 2 weeks",
  "Submit every last workday",
  "Go after 2 months",
  "Schedule every 3 weeks on mon and fri",
  "Run daily",
  "Plan in 2 months",
  "Rent every first friday",
  "Visit next weekend",
  "Visit this weekend",
  "Review every 5th monday",
  "Move 2/29",
  "Plan every dec 31",
  "Plan every second monday jan",
  "End every month until dec 31",
  "Read Tomorrow Will Be Different",
  "Rest everyday",
  "Rest ev day",
  "Stop every other week",
  "Go at midnight",
  "Run in 2 days at noon",
];
for (const today of ["2026-12-15", "2027-01-31", "2028-02-26"]) {
  for (const input of inputs) {
    const dismissed = new Set(
      input.startsWith("Read ") ? ["date:tomorrow"] : []
    );
    const p = parseQuickAdd(input, { today, projects, labels, dismissed });
    const expected = {
      title: p.content,
      due: p.due && {
        date: p.due.date,
        time: p.due.time,
        timeZone: null,
        recurrence: p.due.string,
      },
      projectId: p.projectId,
      labels: p.labels,
      priority: p.priority === null ? null : 5 - p.priority,
      matches: p.tokens.map(({ kind, ...token }) => ({
        ...token,
        type: kind === "repeat" ? "recurrence" : kind,
      })),
    };
    console.log(
      JSON.stringify({ input, today, dismissed: [...dismissed], expected })
    );
  }
}
