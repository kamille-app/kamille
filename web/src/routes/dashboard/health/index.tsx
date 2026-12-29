import { createFileRoute, useNavigate } from "@tanstack/react-router";
import { HealthScreen } from "@/components/health/HealthScreen";
import { validateHealthSearch } from "@/lib/health/page-search";

export const Route = createFileRoute("/dashboard/health/")({
  validateSearch: validateHealthSearch,
  component: HealthPage,
});

function HealthPage() {
  const search = Route.useSearch();
  const navigate = useNavigate();
  return <HealthScreen navigate={navigate} search={search} />;
}
