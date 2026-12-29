import { createFileRoute } from "@tanstack/react-router";
import { RoutineForm } from "@/components/fitness/RoutineForm";

export const Route = createFileRoute("/dashboard/fitness/routines/")({
  component: NewRoutinePage,
});

function NewRoutinePage() {
  return <RoutineForm />;
}
