import { useProvider } from "@/lib/integrations/availability";
import { lazyRouteComponent, Link } from "@tanstack/react-router";
import {
  Suspense,
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { ProgressLog } from "@/components/fitness/ProgressLog";
import {
  HEALTH_TAB_NAMES,
  HealthPhoneHeader,
} from "@/components/health/HealthPhoneHeader";
import { WhoopPanel } from "@/components/health/WhoopPanel";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { useSelectedChipInView } from "@/components/layout/detail-overlay";
import { PageHeader } from "@/components/layout/PageHeader";
import { FadeIn } from "@/components/motion/FadeIn";
import { DailyFoodLog } from "@/components/nutrition/DailyFoodLog";
import { dayTitle } from "@/components/nutrition/DateStepper";
import { FoodDayActions } from "@/components/nutrition/FoodDayActions";
import {
  NutritionLoading,
  NutritionProfileGate,
} from "@/components/nutrition/NutritionProfileGate";
import { RecipesList } from "@/components/recipes/RecipesList";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { useLocalToday } from "@/hooks/use-local-today";
import {
  HEALTH_TABS,
  parseHealthTab,
  type HealthSearch,
  type HealthTab,
} from "@/lib/health/page-search";
import { localToday } from "@/lib/tasks/view";
import { mondayOnOrBefore } from "@/lib/training-week/assemble";

/** Strategy brings the chart library, which no other tab needs. */
const StrategyView = lazyRouteComponent(
  () => import("@/components/nutrition/StrategyView"),
  "StrategyView"
);

const TRIGGER_CLASS = "min-h-11 shrink-0 px-2.5 sm:flex-1 sm:px-3";

/**
 * Hold the food day only when the day change is seen this soon after local
 * midnight. A later observation means the page was not in live use then,
 * even if the document still says visible and focused after sleep.
 */
export const HOLD_WITHIN_MS_AFTER_MIDNIGHT = 60_000;

type HealthNavigate = (options: {
  to: "/dashboard/health";
  search: HealthSearch;
  replace?: boolean;
}) => unknown;

function pageInUse(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

/** Milliseconds since the most recent local midnight. */
export function msAfterLocalMidnight(now = new Date()): number {
  const midnight = new Date(now);
  midnight.setHours(0, 0, 0, 0);
  return now.getTime() - midnight.getTime();
}

function observedNearMidnight(now = new Date()): boolean {
  return msAfterLocalMidnight(now) <= HOLD_WITHIN_MS_AFTER_MIDNIGHT;
}

/** Keep the address as it is, without inventing a food day. */
function passThroughSearch(
  search: HealthSearch,
  patch: Partial<HealthSearch> = {}
): HealthSearch {
  const next: HealthSearch = {
    tab: patch.tab ?? search.tab ?? "food",
    ...(search.add ? { add: true as const } : {}),
    ...(search.photo ? { photo: search.photo } : {}),
    ...((patch.tab ?? search.tab) === "recipes" && search.scope === "friends"
      ? { scope: "friends" as const }
      : {}),
    ...((patch.tab ?? search.tab) === "recipes" && search.q
      ? { q: search.q }
      : {}),
  };
  const date = "date" in patch ? patch.date : search.date;
  if (date) {
    next.date = date;
  }
  if ("add" in patch) {
    if (patch.add) {
      next.add = true;
    } else {
      delete next.add;
    }
  }
  if ("photo" in patch) {
    if (patch.photo) {
      next.photo = patch.photo;
    } else {
      delete next.photo;
    }
  }
  return next;
}

function searchWithDate(search: HealthSearch, date: string): HealthSearch {
  return passThroughSearch(search, { date });
}

/**
 * Health's food day. "Today" is live, but a missing `date` still means the
 * day the person is looking at: if midnight passes while the page is in
 * use, that day is pinned in the address so the log does not jump.
 */
export function HealthScreen({
  search,
  navigate,
}: {
  search: HealthSearch;
  navigate: HealthNavigate;
}) {
  const { tab: requested = "food", date, add, photo, scope, q } = search;
  const whoop = useProvider("whoop");
  const tab = requested === "whoop" && !whoop ? "food" : requested;
  const tabsRef = useSelectedChipInView<HTMLDivElement>(tab, {
    onlyWhenCut: true,
  });
  const today = useLocalToday();
  const previousTodayRef = useRef(today);
  const awayRef = useRef(
    typeof document !== "undefined" ? !pageInUse() : false
  );
  const [heldDay, setHeldDay] = useState<string | null>(null);

  useEffect(() => {
    const markAway = () => {
      awayRef.current = true;
    };
    const onVisible = () => {
      if (document.visibilityState !== "visible") {
        awayRef.current = true;
        return;
      }
      // The day changed while the tab was away: keep holding "away" until
      // `today` updates, so coming back follows the new day.
      if (localToday() === today) {
        awayRef.current = !document.hasFocus();
      }
    };
    const onFocus = () => {
      if (localToday() === today) {
        awayRef.current = document.visibilityState !== "visible";
      }
    };
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("blur", markAway);
    window.addEventListener("focus", onFocus);
    window.addEventListener("pageshow", onFocus);
    return () => {
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("blur", markAway);
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("pageshow", onFocus);
    };
  }, [today]);

  let nextHeld = heldDay;
  if (date) {
    nextHeld = null;
  } else if (today !== previousTodayRef.current) {
    nextHeld =
      awayRef.current || !observedNearMidnight()
        ? null
        : previousTodayRef.current;
  }
  const selectedDate = date ?? nextHeld ?? today;

  useLayoutEffect(() => {
    const previous = previousTodayRef.current;
    previousTodayRef.current = today;
    if (date) {
      if (heldDay != null) {
        setHeldDay(null);
      }
      awayRef.current = !pageInUse();
      return;
    }
    if (today !== previous) {
      awayRef.current = !pageInUse();
    }
    if (nextHeld !== heldDay) {
      setHeldDay(nextHeld);
      if (nextHeld) {
        navigate({
          to: "/dashboard/health",
          search: searchWithDate(search, nextHeld),
          replace: true,
        });
      }
    }
  }, [date, heldDay, navigate, nextHeld, search, today]);

  const clearAddRequest = useCallback(() => {
    navigate({
      to: "/dashboard/health",
      search: passThroughSearch(search, { tab: "food", add: undefined }),
      replace: true,
    });
  }, [navigate, search]);
  const clearPhotoRequest = useCallback(() => {
    navigate({
      to: "/dashboard/health",
      search: passThroughSearch(search, { tab: "food", photo: undefined }),
      replace: true,
    });
  }, [navigate, search]);
  const changeRecipes = useCallback(
    (next: { scope: "mine" | "friends"; query: string }) => {
      const query = next.query.trim() ? next.query : undefined;
      navigate({
        to: "/dashboard/health",
        search: {
          tab: "recipes",
          ...(search.date ? { date: search.date } : {}),
          ...(next.scope === "friends" ? { scope: "friends" as const } : {}),
          ...(query ? { q: query } : {}),
        },
        replace: true,
      });
    },
    [navigate, search]
  );

  // The food day stays in the address, so coming back to Food returns to the
  // same day.
  const changeTab = (next: HealthTab) =>
    navigate({
      to: "/dashboard/health",
      search: passThroughSearch(search, { tab: next }),
      replace: true,
    });
  const changeDay = (next: string) =>
    navigate({
      to: "/dashboard/health",
      search: passThroughSearch(search, {
        tab: "food",
        date: next === today ? undefined : next,
      }),
      replace: true,
    });

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-3 sm:gap-6">
      <DocumentTitle parts={["Health"]} />
      <div className="max-sm:hidden">
        <PageHeader
          subtitle="Food, recipes, targets, measurements and recovery"
          title="Health"
        />
      </div>
      <HealthPhoneHeader
        onTabChange={changeTab}
        tab={tab}
        title={tab === "food" ? dayTitle(selectedDate, today) : undefined}
      >
        {tab === "food" ? (
          <>
            {/* In this week, today is on the strip. */}
            {mondayOnOrBefore(selectedDate) ===
            mondayOnOrBefore(today) ? null : (
              <Button
                className="px-2.5"
                onClick={() => changeDay(today)}
                size="sm"
                type="button"
                variant="outline"
              >
                Today
              </Button>
            )}
            <FoodDayActions
              date={selectedDate}
              onDateChange={changeDay}
              today={today}
            />
          </>
        ) : null}
      </HealthPhoneHeader>
      <Tabs
        className="w-full"
        ref={tabsRef}
        onValueChange={(value) => changeTab(parseHealthTab(value))}
        value={tab}
      >
        <TabsList
          className="h-auto w-full justify-start overflow-x-auto p-1 max-sm:hidden"
          data-chip-row
        >
          {HEALTH_TABS.filter((value) => value !== "whoop" || whoop).map(
            (value) => (
              <TabsTrigger className={TRIGGER_CLASS} key={value} value={value}>
                {HEALTH_TAB_NAMES[value]}
              </TabsTrigger>
            )
          )}
        </TabsList>
        <TabsContent className="sm:mt-6" value="food">
          <FadeIn>
            <NutritionProfileGate>
              {(profile) => (
                <DailyFoodLog
                  date={selectedDate}
                  dateActions={
                    <Button asChild size="sm" variant="outline">
                      <Link to="/dashboard/health/foods">My foods</Link>
                    </Button>
                  }
                  onAddRequestHandled={clearAddRequest}
                  onDateChange={changeDay}
                  onPhotoRequestHandled={clearPhotoRequest}
                  openAddOnLoad={add === true}
                  photoEntryIds={photo}
                  profile={profile}
                />
              )}
            </NutritionProfileGate>
          </FadeIn>
        </TabsContent>
        <TabsContent className="sm:mt-6" value="recipes">
          <FadeIn>
            <RecipesList
              onChange={changeRecipes}
              query={q ?? ""}
              scope={scope === "friends" ? "friends" : "mine"}
            />
          </FadeIn>
        </TabsContent>
        <TabsContent className="sm:mt-6" value="strategy">
          <FadeIn>
            <NutritionProfileGate>
              {(profile) => (
                <Suspense fallback={<NutritionLoading />}>
                  <StrategyView profile={profile} today={today} />
                </Suspense>
              )}
            </NutritionProfileGate>
          </FadeIn>
        </TabsContent>
        <TabsContent className="sm:mt-6" value="measurements">
          <FadeIn>
            <ProgressLog />
          </FadeIn>
        </TabsContent>
        <TabsContent className="sm:mt-6" value="whoop">
          <FadeIn>
            <WhoopPanel />
          </FadeIn>
        </TabsContent>
      </Tabs>
    </div>
  );
}
