import { createFileRoute } from "@tanstack/react-router";
import { ReportsPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/reports")({
  component: ReportsPreview,
});
