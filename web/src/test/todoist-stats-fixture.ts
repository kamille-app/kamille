/**
 * A Todoist `tasks/completed/stats` answer for tests, shaped like a real one.
 */
export const STATS_PAYLOAD = {
  karma_last_update: 12.0,
  karma_trend: "up",
  days_items: [
    {
      date: "2026-12-22",
      total_completed: 3,
      items: [
        { completed: 2, id: "p-work" },
        { completed: 1, id: "p-home" },
      ],
    },
    { date: "2026-12-21", total_completed: 0, items: [] },
  ],
  completed_count: 4120,
  karma_update_reasons: [
    {
      positive_karma_reasons: [2, 9],
      new_karma: 12345.0,
      negative_karma: 0.0,
      positive_karma: 12.0,
      negative_karma_reasons: [],
      time: "2026-12-22T13:44:23.000000Z",
    },
    {
      positive_karma_reasons: [],
      new_karma: 12333.0,
      negative_karma: -5.0,
      positive_karma: 0,
      negative_karma_reasons: [50],
      time: "Sun 21 Dec 2026 09:00:00 +0000",
    },
  ],
  karma: 12345.0,
  week_items: [
    {
      from: "2026-12-22",
      to: "2026-12-28",
      total_completed: 3,
      items: [{ completed: 3, id: "p-work" }],
    },
    { from: "2026-12-15", to: "2026-12-21", total_completed: 27, items: [] },
  ],
  project_colors: { "p-work": "berry_red" },
  karma_graph_data: [
    { date: "2026-12-21", karma_avg: 12333 },
    { date: "2026-12-20", karma_avg: 12300.4 },
  ],
  goals: {
    user: "Cameron",
    user_id: "123",
    ignore_days: [7, 6, 9],
    vacation_mode: 0,
    karma_disabled: 0,
    daily_goal: 5,
    weekly_goal: 25,
    current_daily_streak: { count: 3, start: "2026-12-20", end: "2026-12-22" },
    current_weekly_streak: { count: 2, start: "2026-12-08", end: "2026-12-21" },
    last_daily_streak: { count: 3, start: "2026-12-20", end: "2026-12-22" },
    last_weekly_streak: { count: 2, start: "2026-12-08", end: "2026-12-21" },
    max_daily_streak: { count: 14, start: "2026-10-01", end: "2026-10-14" },
    max_weekly_streak: { count: 6, start: "2026-09-01", end: "2026-10-12" },
  },
};
