import { createFileRoute } from "@tanstack/react-router";
import { OverviewPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/")({
  component: OverviewPreview,
});
