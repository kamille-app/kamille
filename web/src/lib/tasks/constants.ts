/**
 * Shared constants for Kamille tasks. Safe to import from client code.
 *
 * Field shapes follow Todoist's API v1 so a later two-way sync can map
 * fields one to one. Priority uses Todoist's API numbers: 4 is the most
 * urgent and is shown as "P1" in the UI, 1 is the default ("P4").
 */

export const TASK_COLORS = [
  "berry_red",
  "red",
  "orange",
  "yellow",
  "olive_green",
  "lime_green",
  "green",
  "mint_green",
  "teal",
  "sky_blue",
  "light_blue",
  "blue",
  "grape",
  "violet",
  "lavender",
  "magenta",
  "salmon",
  "charcoal",
  "grey",
  "taupe",
] as const;

export type TaskColor = (typeof TASK_COLORS)[number];

/** Hex values Todoist uses for each color key. */
export const TASK_COLOR_HEX: Record<TaskColor, string> = {
  berry_red: "#b8255f",
  red: "#dc4c3e",
  orange: "#c77100",
  yellow: "#b29104",
  olive_green: "#949c31",
  lime_green: "#65a33a",
  green: "#369307",
  mint_green: "#42a393",
  teal: "#148fad",
  sky_blue: "#319dc0",
  light_blue: "#6988a4",
  blue: "#4180ff",
  grape: "#692ec2",
  violet: "#ca3fee",
  lavender: "#a4698c",
  magenta: "#e05095",
  salmon: "#c9766f",
  charcoal: "#808080",
  grey: "#999999",
  taupe: "#8f7a69",
};

export const TASK_VIEW_STYLES = ["list", "board", "calendar"] as const;
export type TaskViewStyle = (typeof TASK_VIEW_STYLES)[number];

export const TASK_DURATION_UNITS = ["minute", "day"] as const;
export type TaskDurationUnit = (typeof TASK_DURATION_UNITS)[number];

export type TaskPriority = 1 | 2 | 3 | 4;

/** UI label for an API priority (4 -> "P1", 1 -> "P4"). */
export function priorityLabel(priority: TaskPriority): string {
  return `P${5 - priority}`;
}

export const INBOX_PROJECT_NAME = "Inbox";
