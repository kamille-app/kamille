import { createFileRoute } from "@tanstack/react-router";
import { JobsPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/jobs")({
  component: JobsPreview,
});
