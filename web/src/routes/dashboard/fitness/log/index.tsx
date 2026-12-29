import { createFileRoute } from "@tanstack/react-router";
import { LogWorkoutForm } from "@/components/fitness/LogWorkoutForm";

export const Route = createFileRoute("/dashboard/fitness/log/")({
  component: LogWorkoutPage,
});

function LogWorkoutPage() {
  return <LogWorkoutForm />;
}
