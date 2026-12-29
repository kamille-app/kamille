/** Reasons and targets accepted by the report dialog. */
export const REPORT_REASONS = [
  { id: "spam", label: "Spam" },
  { id: "harassment", label: "Harassment or hate" },
  { id: "sexual", label: "Sexual content" },
  { id: "violence", label: "Violence or self-harm" },
  { id: "impersonation", label: "Pretending to be someone else" },
  { id: "other", label: "Something else" },
] as const;
export type ReportReason = (typeof REPORT_REASONS)[number]["id"];

export const REPORT_NOTE_MAX_LENGTH = 1000;

/** What is reported, as the website and `/api/v1` name it. */
export type ReportTarget =
  | { type: "person"; userId: string }
  | { type: "post"; postId: string }
  | { type: "comment"; postId: string; commentId: string };
