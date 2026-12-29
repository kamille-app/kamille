import { ChevronLeft, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";

type WeekSwitcherProps = {
  isCurrentWeek: boolean;
  canGoNext: boolean;
  onPrevious: () => void;
  onNext: () => void;
  onThisWeek: () => void;
  className?: string;
};

/**
 * ‹ This week › stepper. Only the arrows can be disabled: on the current
 * week the label is plain text, so no button looks selected by being the
 * one that isn't greyed out. On another week the label becomes a button
 * back to this week.
 */
export function WeekSwitcher({
  isCurrentWeek,
  canGoNext,
  onPrevious,
  onNext,
  onThisWeek,
  className,
}: WeekSwitcherProps) {
  return (
    <div
      aria-label="Choose week"
      className={cn("inline-flex items-center gap-1", className)}
      role="group"
    >
      <Button
        aria-label="Previous week"
        onClick={onPrevious}
        size="icon-sm"
        title="Previous week"
        type="button"
        variant="ghost"
      >
        <ChevronLeft aria-hidden="true" />
      </Button>
      {isCurrentWeek ? (
        <span
          aria-current="date"
          className="inline-flex h-8 min-w-24 items-center justify-center px-3 font-medium text-sm"
        >
          This week
        </span>
      ) : (
        <Button
          className="min-w-24"
          onClick={onThisWeek}
          size="sm"
          title="Back to this week"
          type="button"
          variant="secondary"
        >
          This week
        </Button>
      )}
      <Button
        aria-label="Next week"
        disabled={!canGoNext}
        onClick={onNext}
        size="icon-sm"
        title="Next week"
        type="button"
        variant="ghost"
      >
        <ChevronRight aria-hidden="true" />
      </Button>
    </div>
  );
}
