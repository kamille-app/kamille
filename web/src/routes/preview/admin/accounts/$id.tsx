import { createFileRoute } from "@tanstack/react-router";
import { AccountPreview } from "@/components/admin/AdminPreview";

export const Route = createFileRoute("/preview/admin/accounts/$id")({
  component: PreviewAccount,
});

function PreviewAccount() {
  return <AccountPreview id={Route.useParams().id} />;
}
