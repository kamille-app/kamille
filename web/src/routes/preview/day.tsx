import { createFileRoute, redirect } from "@tanstack/react-router";
import { useLayoutEffect } from "react";
import { DayPage, type DayTake } from "@/components/day/DayPage";
import {
  SAMPLE_DAY,
  SAMPLE_NOW,
  SAMPLE_TODAY,
  SAMPLE_WEEK_FOOD,
  sampleDay,
} from "@/components/day/sample-days";
import { AppShell } from "@/components/layout/AppShell";
import { useTheme } from "@/components/theme/theme-provider";
import { realCalendarDate } from "@/lib/dates/calendar-date";

type PreviewTheme = "dark" | "light";

type PreviewSearch = { take: DayTake; date: string; theme: PreviewTheme };

/** `/preview/day?take=a|b`, with `date` and `theme` for the other states. */
export const Route = createFileRoute("/preview/day")({
  validateSearch: (search: Record<string, unknown>): PreviewSearch => {
    const date =
      typeof search.date === "string" ? realCalendarDate(search.date) : null;
    return {
      take: search.take === "b" ? "b" : "a",
      date: date && date <= SAMPLE_TODAY ? date : SAMPLE_DAY,
      theme: search.theme === "light" ? "light" : "dark",
    };
  },
  beforeLoad: () => {
    if (import.meta.env.PROD) {
      throw redirect({ to: "/" });
    }
  },
  component: PreviewDay,
});

function PreviewDay() {
  const { take, date, theme } = Route.useSearch();
  const navigate = Route.useNavigate();
  const { setTheme } = useTheme();
  useLayoutEffect(() => {
    document.documentElement.classList.remove("light", "dark");
    document.documentElement.classList.add(theme);
    localStorage.setItem("theme", theme);
    setTheme(theme);
  }, [setTheme, theme]);

  return (
    <AppShell
      currentPath="/dashboard"
      notifications={false}
      pageName="Day"
      search={false}
      streak={false}
      tabBar
    >
      <DayPage
        day={sampleDay(date)}
        now={SAMPLE_NOW}
        onDateChange={(next) =>
          navigate({ search: (search) => ({ ...search, date: next }) })
        }
        take={take}
        today={SAMPLE_TODAY}
        week={SAMPLE_WEEK_FOOD}
      />
    </AppShell>
  );
}
