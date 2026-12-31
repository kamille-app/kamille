import {
  Annoyed,
  Frown,
  Laugh,
  type LucideIcon,
  Meh,
  Smile,
} from "lucide-react";
import { MOODS, type Mood } from "@/lib/journal/journal";
import { cn } from "@/lib/utils";

/** Orange to blue, with grey between: no mood is marked as wrong. */
const LOOK: Record<Mood, { name: string; icon: LucideIcon; tint: string }> = {
  rough: {
    name: "Rough",
    icon: Frown,
    tint: "bg-[color-mix(in_oklab,var(--macro-calories)_34%,transparent)]",
  },
  low: {
    name: "Low",
    icon: Annoyed,
    tint: "bg-[color-mix(in_oklab,var(--macro-calories)_16%,transparent)]",
  },
  okay: { name: "Okay", icon: Meh, tint: "bg-foreground/8" },
  good: {
    name: "Good",
    icon: Smile,
    tint: "bg-[color-mix(in_oklab,var(--primary)_18%,transparent)]",
  },
  great: {
    name: "Great",
    icon: Laugh,
    tint: "bg-[color-mix(in_oklab,var(--primary)_36%,transparent)]",
  },
};

export const moodName = (mood: Mood) => LOOK[mood].name;
export const moodTint = (mood: Mood) => LOOK[mood].tint;

export function MoodFace({
  mood,
  className,
}: {
  mood: Mood;
  className?: string;
}) {
  const { icon: Icon } = LOOK[mood];
  return <Icon aria-hidden="true" className={className} strokeWidth={1.75} />;
}

/** Five faces. The chosen one again takes the mood away. */
export function MoodPicker({
  value,
  onChange,
  label,
  className,
}: {
  value: Mood | null;
  onChange: (mood: Mood | null) => void;
  label: string;
  className?: string;
}) {
  return (
    <div
      aria-label={label}
      className={cn("flex items-center gap-1", className)}
      role="group"
    >
      {MOODS.map((mood) => {
        const on = value === mood;
        return (
          <button
            aria-label={moodName(mood)}
            aria-pressed={on}
            className={cn(
              "flex h-10 min-w-10 items-center justify-center gap-1.5 rounded-full px-2.5 font-medium text-sm outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring",
              on
                ? moodTint(mood)
                : "text-muted-foreground hover:bg-foreground/5 hover:text-foreground"
            )}
            key={mood}
            onClick={() => onChange(on ? null : mood)}
            title={moodName(mood)}
            type="button"
          >
            <MoodFace className="size-5" mood={mood} />
            {on ? <span>{moodName(mood)}</span> : null}
          </button>
        );
      })}
    </div>
  );
}
