import { cn } from "@/lib/utils";

type WhoopDayBadgeProps = {
  recoveryScore: number | null;
  strain: number | null;
  /** Whoop steps for the day's cycle. Only the Dashboard week passes it. */
  stepCount?: number | null;
  className?: string;
};

function recoveryLabel(value: number | null): string | null {
  if (value == null || !Number.isFinite(value)) {
    return null;
  }
  return String(Math.round(value));
}

function strainLabel(value: number | null): string | null {
  if (value == null || !Number.isFinite(value)) {
    return null;
  }
  return value.toLocaleString(undefined, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

function stepsLabel(value: number | null | undefined): string | null {
  if (value == null || !Number.isFinite(value) || value < 0) {
    return null;
  }
  return Math.round(value).toLocaleString();
}

export function WhoopDayBadge({
  recoveryScore,
  strain,
  stepCount,
  className,
}: WhoopDayBadgeProps) {
  const recovery = recoveryLabel(recoveryScore);
  const strainText = strainLabel(strain);
  const steps = stepsLabel(stepCount);
  if (recovery == null && strainText == null && steps == null) {
    return null;
  }

  const label = [
    recovery != null ? `Recovery ${recovery}` : null,
    strainText != null ? `Strain ${strainText}` : null,
    steps != null ? `Steps ${steps}` : null,
  ]
    .filter((part) => part != null)
    .join(", ");

  return (
    <span
      aria-label={label}
      className={cn(
        "surface-content metric inline-flex max-w-full flex-wrap items-center gap-x-2 gap-y-0.5 rounded-full px-2 py-0.5 font-medium text-xs",
        className
      )}
      title={label}
    >
      {recovery != null ? (
        <span>
          <span className="text-muted-foreground">Recovery </span>
          {recovery}
        </span>
      ) : null}
      {strainText != null ? (
        <span>
          <span className="text-muted-foreground">Strain </span>
          {strainText}
        </span>
      ) : null}
      {steps != null ? (
        <span>
          <span className="text-muted-foreground">Steps </span>
          {steps}
        </span>
      ) : null}
    </span>
  );
}
