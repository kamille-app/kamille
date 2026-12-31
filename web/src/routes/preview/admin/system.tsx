import { createFileRoute } from "@tanstack/react-router";
import { SystemPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/system")({
  component: SystemPreview,
});
