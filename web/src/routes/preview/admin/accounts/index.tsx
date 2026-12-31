import { createFileRoute } from "@tanstack/react-router";
import { AccountsPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/accounts/")({
  component: AccountsPreview,
});
