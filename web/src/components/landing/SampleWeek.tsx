import {
  ArrowLeft,
  ArrowRight,
  CircleCheck,
  HeartPulse,
  Moon,
  Utensils,
} from "lucide-react";
import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { SampleDay } from "./SampleDay";
import { SampleRotationBar } from "./SampleRotationBar";
import { SiteHeader } from "./SiteChrome";
import { days, type DiaryDay, type Moment } from "./sample-week";
import { sampleRotationMs, useSampleRotation } from "./useSampleRotation";
import landscape from "./landscape.svg?raw";
import "./illustrated-week.css";

function Summary({
  day,
  done,
  tasks,
  open,
}: {
  day: DiaryDay;
  done: boolean;
  tasks: string;
  open: boolean;
}) {
  const metrics = [
    { label: "Sleep", value: day.sleep, icon: Moon, color: "text-primary" },
    {
      label: "Recovery",
      value: day.recovery,
      icon: HeartPulse,
      color: "text-success",
    },
    {
      label: "Protein",
      value: day.protein,
      icon: Utensils,
      color: "text-warning",
    },
    { label: "Tasks", value: tasks, icon: CircleCheck, color: "text-chart-4" },
  ];
  return (
    <div
      className={
        open ? "sample-pane week-summary is-active" : "sample-pane week-summary"
      }
      aria-hidden={!open}
      inert={!open}
    >
      <div>
        <h3 className="landing-title">{day.title}</h3>
        <p>{day.story(done)}</p>
      </div>
      <dl className="grid grid-cols-2 gap-x-4 tabular-nums">
        {metrics.map(({ label, value, icon: Icon, color }) => (
          <div key={label}>
            <dt className="flex items-center gap-2 text-muted-foreground">
              <Icon aria-hidden className={color} size={16} />
              {label}
            </dt>
            <dd className="pl-6">{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  );
}

export function SampleWeek() {
  const rotation = useSampleRotation(days.length, sampleRotationMs.week);
  const { index } = rotation;
  const day = days[index];
  const [completed, setCompleted] = useState(() =>
    days.map((day) => day.taskDone)
  );
  const done = completed[index];
  const tasks = `${done ? day.totalTasks : day.totalTasks - 1} of ${day.totalTasks}`;
  // No moment selected means the visitor is looking at the week overview.
  const [moment, setMoment] = useState<Moment | null>(null);
  const diary = moment !== null;
  const switchView = useRef<HTMLButtonElement>(null);
  const sky = {
    sleep: "dawn",
    activity: day.scene,
    music: "bike",
    task: "walk",
  }[moment ?? "activity"];

  function pickDay(next: number) {
    rotation.choose(next);
    if (diary) setMoment("activity");
  }

  function pickMoment(next: Moment) {
    setMoment(next);
    if (next === "task") {
      setCompleted((current) =>
        current.map((value, i) => (i === index ? !value : value))
      );
    }
  }

  return (
    <div
      className="landing-hero"
      id="day"
      data-sky={sky}
      data-scene={day.scene}
      data-moment={moment ?? "activity"}
    >
      <SiteHeader home />
      <div className="week-layout">
        <div className="week-intro">
          <h1 className="landing-title">
            Life, <br />
            in context.
          </h1>
          <p>One diary for your workouts, meals, music, and to-dos.</p>
        </div>
        {/* Only the bundled illustration is inlined. The surrounding CSS switches its layers. */}
        <div
          aria-hidden="true"
          className="week-landscape"
          dangerouslySetInnerHTML={{ __html: landscape }}
        />
        <section
          aria-labelledby="week"
          className="min-w-0"
          onKeyDown={(event) => {
            if (diary && event.key === "Escape") {
              setMoment(null);
              switchView.current?.focus({ preventScroll: true });
            }
          }}
        >
          <div
            className="week-card glass-hero"
            ref={rotation.cardRef}
            {...rotation.cardProps}
          >
            <div className="flex items-center gap-2.5">
              <span
                aria-hidden="true"
                className="grid size-[38px] shrink-0 place-items-center rounded-full bg-primary/15 text-lg font-semibold text-primary"
              >
                S
              </span>
              <div>
                <h2
                  id="week"
                  className="font-semibold tracking-tight scroll-mt-24"
                >
                  {diary ? "Sophie’s diary" : "Sophie’s week"}
                </h2>
                <p className="text-muted-foreground">
                  {diary ? `${day.weekday}, May ${day.date}` : "May 12 – 18"}
                </p>
              </div>
              <span className="ml-auto rounded-full bg-secondary px-2.5 py-1 text-[11px] font-medium text-muted-foreground">
                Sample
              </span>
            </div>
            <fieldset className="week-dates grid min-w-0 grid-cols-7">
              <legend className="sr-only">Day of Sophie’s week in May</legend>
              {days.map(({ weekday, date }, i) => (
                <label key={date} className="cursor-pointer">
                  <input
                    type="radio"
                    name="sample-day"
                    value={date}
                    checked={index === i}
                    className="peer sr-only"
                    // Clicking the current date also stops rotation.
                    onClick={index === i ? () => pickDay(i) : undefined}
                    onKeyDown={(event) => {
                      if (event.key === " " || event.key === "Enter")
                        pickDay(i);
                    }}
                    onChange={() => pickDay(i)}
                  />
                  <span className="grid place-items-center rounded-[13px] text-muted-foreground peer-checked:bg-primary peer-checked:text-primary-foreground peer-focus-visible:ring-2 peer-focus-visible:ring-ring peer-focus-visible:ring-offset-2">
                    {weekday.slice(0, 3)} <b>{date}</b>
                  </span>
                </label>
              ))}
            </fieldset>
            <div
              className="sample-stack"
              aria-live={rotation.live}
              aria-atomic={!diary}
            >
              <Summary day={day} done={done} tasks={tasks} open={!diary} />
              <SampleDay
                day={day}
                moment={moment}
                select={pickMoment}
                taskDone={done}
                tasks={tasks}
              />
            </div>
            <Button
              type="button"
              ref={switchView}
              variant={diary ? "secondary" : "default"}
              className="week-switch w-full"
              aria-expanded={diary}
              onClick={() => {
                rotation.choose(index);
                setMoment(diary ? null : "activity");
              }}
            >
              {diary ? (
                <>
                  <ArrowLeft aria-hidden />
                  Back to the week
                </>
              ) : (
                <>
                  Open {day.weekday}’s diary
                  <ArrowRight aria-hidden />
                </>
              )}
            </Button>
          </div>
          <SampleRotationBar {...rotation.bar} />
        </section>
      </div>
    </div>
  );
}
