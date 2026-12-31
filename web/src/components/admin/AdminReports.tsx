import { useState } from "react";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { AdminPage } from "./AdminPage";
import type { AdminReport } from "./types";

type Outcome = NonNullable<AdminReport["outcome"]>;

const OUTCOMES: Record<Outcome, string> = {
  dismissed: "Left as it was",
  comment_removed: "Comment removed",
  post_hidden: "Post made private",
};

export function AdminReports({
  reports,
  onClose,
}: {
  reports: AdminReport[];
  onClose: (id: string, outcome: Outcome) => void;
}) {
  const [showClosed, setShowClosed] = useState(false);
  const shown = reports.filter((report) => showClosed || !report.outcome);
  return (
    <AdminPage subtitle="What people asked you to look at." title="Reports">
      <div className="flex items-center gap-2">
        <Switch
          checked={showClosed}
          id="admin-closed-reports"
          onCheckedChange={setShowClosed}
        />
        <Label htmlFor="admin-closed-reports">Show closed reports</Label>
      </div>
      {shown.length === 0 ? (
        <p className="text-muted-foreground text-sm">No open reports.</p>
      ) : (
        <ul className="table-surface divide-y">
          {shown.map((report) => (
            <ReportItem key={report.id} onClose={onClose} report={report} />
          ))}
        </ul>
      )}
    </AdminPage>
  );
}

function ReportItem({
  report,
  onClose,
}: {
  report: AdminReport;
  onClose: (id: string, outcome: Outcome) => void;
}) {
  const what =
    report.kind === "person"
      ? report.reported
      : `${report.reported}’s ${report.kind}`;
  return (
    <li className="space-y-3 px-3 py-4">
      <div>
        <p className="font-medium text-sm">
          {what} · {report.reason}
        </p>
        <p className="text-muted-foreground text-sm">
          Reported by {report.reporter ?? "a deleted account"}{" "}
          <TimeAgo date={report.createdAt} />
        </p>
      </div>
      {report.text ? (
        <blockquote className="max-w-prose break-words border-l-2 pl-3 text-sm">
          {report.text}
        </blockquote>
      ) : null}
      {report.note ? (
        <p className="max-w-prose break-words text-sm">
          <span className="text-muted-foreground">Their note: </span>
          {report.note}
        </p>
      ) : null}
      {report.outcome ? (
        <p className="text-muted-foreground text-sm">
          {OUTCOMES[report.outcome]}.
        </p>
      ) : (
        <div className="flex flex-wrap gap-2">
          {report.kind === "comment" ? (
            <Button
              onClick={() => onClose(report.id, "comment_removed")}
              size="sm"
              type="button"
              variant="outline"
            >
              Remove comment
            </Button>
          ) : null}
          {report.kind === "post" ? (
            <Button
              onClick={() => onClose(report.id, "post_hidden")}
              size="sm"
              type="button"
              variant="outline"
            >
              Make post private
            </Button>
          ) : null}
          <Button
            onClick={() => onClose(report.id, "dismissed")}
            size="sm"
            type="button"
            variant="outline"
          >
            Leave it as it is
          </Button>
        </div>
      )}
    </li>
  );
}
