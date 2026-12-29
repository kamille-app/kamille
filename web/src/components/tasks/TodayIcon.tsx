import { cn } from "@/lib/utils";

/**
 * Todoist's Today icon: a calendar page showing today's day of the month.
 * `today` is the view's day as `YYYY-MM-DD`.
 */
export function TodayIcon({
  today,
  className,
}: {
  today: string;
  className?: string;
}) {
  const day = Number(today.slice(8, 10)) || "";
  return (
    <svg
      aria-hidden="true"
      className={cn("shrink-0", className)}
      fill="none"
      viewBox="0 0 24 24"
    >
      <rect
        height="18"
        rx="4"
        stroke="currentColor"
        strokeWidth="2"
        width="18"
        x="3"
        y="3"
      />
      <path d="M3 8h18" stroke="currentColor" strokeWidth="2" />
      <text
        fill="currentColor"
        fontFamily="inherit"
        fontSize="9"
        fontWeight="700"
        textAnchor="middle"
        x="12"
        y="17.5"
      >
        {day}
      </text>
    </svg>
  );
}
