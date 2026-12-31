import { Link } from "@tanstack/react-router";
import { ChevronDown } from "lucide-react";
import { useState } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Button } from "@/components/ui/button";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  AdminPage,
  AdminRow,
  AdminRows,
  AdminSection,
  AdminStatus,
} from "./AdminPage";
import { times } from "./attention";
import { jobLabel, queueLabel } from "./jobs";
import { ADMIN_PATHS } from "./paths";
import { SERVICE_NAMES } from "./services";
import type { AdminJobsData, AdminQueue, AdminSync } from "./types";

export function AdminJobs({ jobs }: { jobs: AdminJobsData }) {
  const [problemsOnly, setProblemsOnly] = useState(false);
  const syncs = problemsOnly
    ? jobs.syncs.filter((sync) => sync.status === "failed")
    : jobs.syncs;
  return (
    <AdminPage subtitle="Background work, and what went wrong." title="Jobs">
      <AdminSection
        description="From the last 30 days. The reason is in the server log, not here."
        title="Failures"
      >
        {jobs.problems.length === 0 ? (
          <p className="text-muted-foreground text-sm">No job has failed.</p>
        ) : (
          <AdminRows>
            {jobs.problems.map((problem) => (
              <AdminRow
                description={
                  <>
                    Last <TimeAgo date={problem.lastSeenAt} />
                    {problem.count > 1 ? (
                      <>
                        , first <TimeAgo date={problem.firstSeenAt} />
                      </>
                    ) : null}
                  </>
                }
                key={problem.job}
                label={jobLabel(problem.job)}
              >
                <span className="metric text-muted-foreground">
                  {times(problem.count)}
                </span>
              </AdminRow>
            ))}
          </AdminRows>
        )}
      </AdminSection>

      <AdminSection title="Right now">
        <AdminRows>
          {jobs.queues.map((queue) => (
            <AdminRow
              description={queueText(queue)}
              key={queue.name}
              label={queueLabel(queue.name)}
            >
              <QueueStatus queue={queue} />
            </AdminRow>
          ))}
        </AdminRows>
      </AdminSection>

      <AdminSection
        aside={
          <div className="flex items-center gap-2">
            <Switch
              checked={problemsOnly}
              id="admin-failed-syncs"
              onCheckedChange={setProblemsOnly}
            />
            <Label htmlFor="admin-failed-syncs">Only failed</Label>
          </div>
        }
        title="Recent syncs"
      >
        {syncs.length === 0 ? (
          <p className="text-muted-foreground text-sm">
            {problemsOnly ? "No recent sync failed." : "No syncs yet."}
          </p>
        ) : (
          <ul className="table-surface divide-y">
            {syncs.map((sync) => (
              <SyncRow key={sync.id} sync={sync} />
            ))}
          </ul>
        )}
      </AdminSection>

      <Collapsible className="space-y-3">
        <CollapsibleTrigger asChild>
          <Button className="group -ml-3" type="button" variant="ghost">
            <ChevronDown
              aria-hidden
              className="transition-transform group-data-[state=closed]:-rotate-90"
            />
            All schedules
          </Button>
        </CollapsibleTrigger>
        <CollapsibleContent>
          <AdminRows>
            {jobs.schedules.map((schedule) => (
              <AdminRow
                description={schedule.every}
                key={schedule.job}
                label={jobLabel(schedule.job)}
              >
                <span className="text-muted-foreground">
                  <TimeAgo date={schedule.nextRunAt} />
                </span>
              </AdminRow>
            ))}
          </AdminRows>
        </CollapsibleContent>
      </Collapsible>
    </AdminPage>
  );
}

function queueText(queue: AdminQueue): string {
  if (!queue.on) return "Off on this server.";
  const parts = [
    queue.running > 0 ? `${queue.running} running` : null,
    queue.waiting > 0 ? `${queue.waiting} waiting` : null,
    queue.delayed > 0 ? `${queue.delayed} planned for later` : null,
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(", ") : "Nothing to do.";
}

function QueueStatus({ queue }: { queue: AdminQueue }) {
  if (!queue.on) return <AdminStatus tone="off">Off</AdminStatus>;
  return queue.running + queue.waiting > 0 ? (
    <AdminStatus tone="good">Working</AdminStatus>
  ) : (
    <AdminStatus tone="good">Ready</AdminStatus>
  );
}

function SyncRow({ sync }: { sync: AdminSync }) {
  return (
    <li className="flex items-center gap-3 px-3 py-3">
      <span className="[&>*]:size-6">
        <ServiceLogo slug={sync.slug} />
      </span>
      <div className="min-w-0 flex-1">
        <p className="text-sm">
          <span className="font-medium">{SERVICE_NAMES[sync.slug]}</span>
          <span className="text-muted-foreground"> for </span>
          <Link
            className="underline-offset-4 hover:underline"
            params={{ id: sync.account.id }}
            to={ADMIN_PATHS.account}
          >
            {sync.account.name}
          </Link>
        </p>
        <p className="break-words text-muted-foreground text-sm">{sync.text}</p>
      </div>
      <div className="shrink-0 text-right">
        {sync.status === "failed" ? (
          <AdminStatus tone="bad">Failed</AdminStatus>
        ) : sync.status === "running" ? (
          <AdminStatus tone="careful">Running</AdminStatus>
        ) : null}
        <p className="text-muted-foreground text-xs">
          <TimeAgo date={sync.startedAt} />
        </p>
      </div>
    </li>
  );
}
