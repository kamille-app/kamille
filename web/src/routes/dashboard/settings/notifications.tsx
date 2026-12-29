import { createFileRoute } from "@tanstack/react-router";
import { NotificationSettings } from "@/components/settings/NotificationSettings";

export const Route = createFileRoute("/dashboard/settings/notifications")({
  component: NotificationSettings,
});
