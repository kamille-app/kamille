import { Check } from "lucide-react";
import { useEffect, useRef } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import type { DiaryDay, Moment } from "./sample-week";

type SampleDayProps = {
  day: DiaryDay;
  moment: Moment | null;
  select: (moment: Moment) => void;
  taskDone: boolean;
  tasks: string;
};

export function SampleDay({
  day,
  moment,
  select,
  taskDone,
  tasks,
}: SampleDayProps) {
  const first = useRef<HTMLButtonElement>(null);
  const open = moment !== null;
  useEffect(() => {
    if (open) first.current?.focus({ preventScroll: true });
  }, [open]);

  const entries = [
    {
      moment: "sleep",
      service: "WHOOP",
      title: day.scene === "rest" ? "Woke up" : "Woke up rested",
      detail: `${day.sleep} of sleep`,
      aside: `${day.recovery} recovery`,
    },
    {
      moment: "activity",
      service: day.activity.service,
      title: day.activity.title,
      detail: day.activity.time,
      aside: day.activity.detail,
    },
    {
      moment: "music",
      service: "Spotify",
      title: day.artist,
      detail: day.listening,
      aside: (
        <span
          aria-hidden="true"
          className="grid size-[26px] place-items-center rounded-full bg-foreground text-[10px] font-semibold text-background"
        >
          {day.artist
            .split(" ")
            .map((part) => part[0])
            .join("")}
        </span>
      ),
    },
  ] as const;

  return (
    <div
      className={
        open
          ? "sample-pane diary-entries is-active"
          : "sample-pane diary-entries"
      }
      aria-hidden={!open}
      inert={!open}
    >
      {entries.map((entry) => (
        <button
          key={entry.moment}
          type="button"
          ref={entry.moment === "sleep" ? first : undefined}
          aria-pressed={moment === entry.moment}
          onClick={() => select(entry.moment)}
        >
          <ServiceLogo slug={entry.service.toLowerCase()} />
          <span>
            <span className="sr-only">{entry.service} </span>
            <strong>{entry.title}</strong>
            <small>{entry.detail}</small>
          </span>
          <span className="text-right tabular-nums">{entry.aside}</span>
        </button>
      ))}
      <button
        type="button"
        className="diary-task"
        aria-pressed={taskDone}
        onClick={() => select("task")}
      >
        <ServiceLogo slug="todoist" />
        <span>
          <span className="sr-only">Todoist </span>
          <strong>{day.task}</strong>
          <small>{tasks} tasks done</small>
        </span>
        <span className="grid size-5 place-items-center rounded-full border border-primary">
          {taskDone && (
            <Check aria-hidden className="size-3.5" strokeWidth={3} />
          )}
        </span>
      </button>
    </div>
  );
}
