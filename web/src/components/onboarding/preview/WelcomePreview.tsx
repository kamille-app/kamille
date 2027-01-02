import { Link } from "@tanstack/react-router";
import type { ReactNode } from "react";
import { TodayRow } from "@/components/dashboard/TodayRow";
import { WeekPanel } from "@/components/dashboard/WeekPanel";
import { useLocalToday } from "@/hooks/use-local-today";
import { actionLabel, AREAS, firstStep } from "../areas";
import { FirstSteps, HiddenNote } from "../FirstSteps";
import { GettingStarted } from "../GettingStarted";
import { WelcomePicker } from "../WelcomePicker";
import { AREA_PAGES } from "./pages";
import { PreviewFrame } from "./PreviewFrame";
import {
  firstRun,
  firstWeek,
  SERVERS,
  type ServerName,
  useFirstRun,
} from "./state";

/** How many pages take B's card names. */
const LINKS = 3;

const nothing = () => {};

/** The Dashboard on day one, both ways. */
export function WelcomePreview({
  take,
  server,
  bare,
}: {
  take: "a" | "b";
  server: ServerName;
  bare?: true;
}) {
  const { areas, done, hidden } = useFirstRun();
  const { offers } = SERVERS[server];
  const frame = (children: ReactNode) => (
    <PreviewFrame bare={bare} server={server} take={take} title="Dashboard">
      {children}
    </PreviewFrame>
  );

  if (take === "a" && areas === null) {
    return frame(
      <WelcomePicker
        name="Alex"
        offers={offers}
        onDone={firstRun.pick}
        onSkip={() => firstRun.pick([])}
      />
    );
  }

  const steps = (take === "a" ? (areas ?? []) : AREAS).flatMap(
    (area) => firstStep(area, offers) ?? []
  );
  if (take === "a") {
    return frame(
      <Dashboard
        above={
          steps.length === 0 ? null : hidden ? (
            <Hidden finished={steps.every((step) => done[step.id])} />
          ) : (
            <FirstSteps
              done={done}
              onDone={firstRun.finish}
              onHide={() => firstRun.hide(true)}
              steps={steps}
            />
          )
        }
      />
    );
  }

  const links = steps.slice(0, LINKS).map((step) => ({
    id: step.id,
    label: actionLabel(step.first),
    done: done[step.id] !== undefined,
  }));
  const finished = links.every((link) => link.done);
  return frame(
    <Dashboard
      above={hidden ? <Hidden finished={finished} /> : null}
      beside={
        hidden || finished ? null : (
          <GettingStarted
            links={links}
            onHide={() => firstRun.hide(true)}
            renderLink={(link, row, className) => (
              <Link
                className={className}
                search={{
                  page: AREA_PAGES[link.id as keyof typeof AREA_PAGES],
                  server,
                  bare,
                }}
                to="/preview/empty"
              >
                {row}
              </Link>
            )}
          />
        )
      }
    />
  );
}

/** A finished card closes without a word. */
function Hidden({ finished }: { finished: boolean }) {
  return finished ? null : <HiddenNote onUndo={() => firstRun.hide(false)} />;
}

/** The real week, with nothing in it but what was done just now. */
function Dashboard({
  above,
  beside,
}: {
  above?: ReactNode;
  beside?: ReactNode;
}) {
  const { done } = useFirstRun();
  const today = useLocalToday();
  const week = firstWeek(today, done);
  const day = week.days.find(({ isToday }) => isToday)!;
  return (
    <WeekPanel
      distanceUnit="km"
      onNext={nothing}
      onPrevious={nothing}
      onThisWeek={nothing}
      streakAndGoals={beside}
      todayFallback={
        <div className="flex min-w-0 flex-col gap-6 *:min-w-0 [&>[data-testid=today-row]]:grow">
          {above}
          <TodayRow
            day={day}
            distanceUnit="km"
            targetCaloriesKcal={null}
            targetProteinG={null}
            temperatureUnit="c"
            weightUnit="kg"
          />
        </div>
      }
      week={week}
      weightUnit="kg"
    />
  );
}
