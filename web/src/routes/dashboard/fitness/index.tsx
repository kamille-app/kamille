import {
  createFileRoute,
  Link,
  redirect,
  useNavigate,
} from "@tanstack/react-router";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { ExercisesBrowser } from "@/components/fitness/ExercisesBrowser";
import { WorkoutsTable } from "@/components/fitness/WorkoutsTable";
import { RoutinesTable } from "@/components/fitness/RoutinesTable";
import { FitnessIntegrationsRail } from "@/components/fitness/FitnessIntegrationsRail";
import { FitnessSettings } from "@/components/fitness/FitnessSettings";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { FadeIn } from "@/components/motion/FadeIn";
import { useQuery } from "@tanstack/react-query";

const FITNESS_TABS = [
  "activities",
  "routines",
  "exercises",
  "settings",
] as const;

type FitnessTab = (typeof FITNESS_TABS)[number];

function isFitnessTab(value: string): value is FitnessTab {
  return FITNESS_TABS.some((tab) => tab === value);
}

function parseFitnessTab(value: unknown): FitnessTab {
  if (typeof value === "string" && isFitnessTab(value)) {
    return value;
  }
  return "activities";
}

export const Route = createFileRoute("/dashboard/fitness/")({
  validateSearch: (
    search: Record<string, unknown>
  ): { tab?: FitnessTab | "progress" } => {
    if (search.tab === "progress") {
      return { tab: "progress" };
    }
    return { tab: parseFitnessTab(search.tab) };
  },
  beforeLoad: ({ search }) => {
    if (search.tab === "progress") {
      throw redirect({
        to: "/dashboard/health",
        search: { tab: "measurements" },
      });
    }
  },
  component: FitnessPage,
});

function WorkoutStartButton() {
  const running = useQuery({
    queryKey: ["fitness", "live"],
    queryFn: async () => {
      const response = await fetch("/api/fitness/live", {
        credentials: "include",
      });
      if (!response.ok) {
        // A 404 is the normal answer between workouts. Finish the small
        // no-store response even when there is no workout to render.
        await response.text();
        if (response.status === 404) {
          return null;
        }
        throw new Error("Couldn't check for a workout in progress");
      }
      return response.json() as Promise<{ title?: string }>;
    },
  });
  if (running.data) {
    return (
      <>
        <Button asChild>
          <Link to="/dashboard/fitness/live">Resume workout</Link>
        </Button>
        <Button asChild variant="outline">
          <Link to="/dashboard/fitness/log">Log workout</Link>
        </Button>
      </>
    );
  }
  if (running.isError) {
    // Not known whether one is running. That page resumes it or offers to
    // start one.
    return (
      <>
        <Button asChild variant="outline">
          <Link to="/dashboard/fitness/live">Start or resume workout</Link>
        </Button>
        <Button asChild>
          <Link to="/dashboard/fitness/log">Log workout</Link>
        </Button>
      </>
    );
  }
  return (
    <>
      <Button asChild variant="outline">
        <Link search={{ start: true }} to="/dashboard/fitness/live">
          Start workout
        </Link>
      </Button>
      <Button asChild>
        <Link to="/dashboard/fitness/log">Log workout</Link>
      </Button>
    </>
  );
}

function FitnessPage() {
  const { tab = "activities" } = Route.useSearch();
  const navigate = useNavigate();

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Fitness"]} />
      <FitnessIntegrationsRail
        actions={
          <div className="flex flex-nowrap items-center gap-2">
            <WorkoutStartButton />
          </div>
        }
      />

      <Tabs
        className="w-full"
        onValueChange={(value) => {
          navigate({
            to: "/dashboard/fitness",
            search: { tab: parseFitnessTab(value) },
            replace: true,
          });
        }}
        value={tab}
      >
        <TabsList className="h-auto w-full justify-start overflow-x-auto p-1">
          <TabsTrigger
            className="min-h-11 shrink-0 sm:flex-1"
            value="activities"
          >
            Activities
          </TabsTrigger>
          <TabsTrigger className="min-h-11 shrink-0 sm:flex-1" value="routines">
            Routines
          </TabsTrigger>
          <TabsTrigger
            className="min-h-11 shrink-0 sm:flex-1"
            value="exercises"
          >
            Exercises
          </TabsTrigger>
          <TabsTrigger className="min-h-11 shrink-0 sm:flex-1" value="settings">
            Settings
          </TabsTrigger>
        </TabsList>
        <TabsContent className="mt-6" value="activities">
          <FadeIn>
            <WorkoutsTable />
          </FadeIn>
        </TabsContent>
        <TabsContent className="mt-6" value="routines">
          <FadeIn>
            <RoutinesTable />
          </FadeIn>
        </TabsContent>
        <TabsContent className="mt-6" value="exercises">
          <FadeIn>
            <ExercisesBrowser />
          </FadeIn>
        </TabsContent>
        <TabsContent className="mt-6" value="settings">
          <FadeIn>
            <FitnessSettings />
          </FadeIn>
        </TabsContent>
      </Tabs>
    </div>
  );
}
