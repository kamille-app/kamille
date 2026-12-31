import { TimeAgo } from "@/components/time/TimeAgo";
import { formatStorageSize } from "@/lib/files/storage-size";
import {
  AdminFigures,
  AdminPage,
  AdminRow,
  AdminRows,
  AdminSection,
  AdminStatus,
  formatCount,
} from "./AdminPage";
import type { AdminService, AdminSystemData } from "./types";

export function AdminSystem({ system }: { system: AdminSystemData }) {
  const { migrations, mail, files } = system;
  const behind = migrations.applied < migrations.expected;
  return (
    <AdminPage
      subtitle="Version, health and settings of this server."
      title="System"
    >
      <AdminFigures
        figures={[
          { label: "Version", value: system.version },
          { label: "Started", value: <TimeAgo date={system.startedAt} /> },
          {
            label: "Memory",
            value: formatStorageSize(system.memoryBytes),
            detail: `of ${formatStorageSize(system.memoryLimitBytes)} before a restart`,
          },
          {
            label: "Files",
            value: formatStorageSize(files.bytes),
            detail:
              files.waitingForDeletion > 0
                ? `${formatCount(files.waitingForDeletion)} waiting to be deleted`
                : `${formatCount(files.count)} files`,
          },
        ]}
      />

      <AdminSection title="Health">
        <AdminRows>
          {system.checks.map((check) => (
            <AdminRow
              description={check.description}
              key={check.id}
              label={check.label}
            >
              {check.ok ? (
                <AdminStatus tone="good">Working</AdminStatus>
              ) : (
                <AdminStatus tone="bad">Not working</AdminStatus>
              )}
            </AdminRow>
          ))}
          <AdminRow
            description={`${migrations.applied} of ${migrations.expected} migrations applied.`}
            label="Database version"
          >
            {behind ? (
              <AdminStatus tone="bad">Behind</AdminStatus>
            ) : (
              <AdminStatus tone="good">Up to date</AdminStatus>
            )}
          </AdminRow>
        </AdminRows>
      </AdminSection>

      <AdminSection
        description="Change these in the settings files on the server, then recreate the API. Kamille reads them when it starts."
        title="Sending"
      >
        <AdminRows>
          <AdminRow description={mailText(mail)} label="Email">
            {mail.mode === "live" ? (
              <AdminStatus tone="good">On</AdminStatus>
            ) : mail.mode === "allowlist" ? (
              <AdminStatus tone="careful">Listed only</AdminStatus>
            ) : (
              <AdminStatus tone="off">Off</AdminStatus>
            )}
          </AdminRow>
          <AdminRow
            description="An email to administrators when a background job fails."
            label="Failure alerts"
          >
            <OnOff on={mail.mode === "live" && mail.jobAlerts} />
          </AdminRow>
          <AdminRow
            description="Alerts on phones that have the app."
            label="Phone notifications"
          >
            <OnOff on={system.push} />
          </AdminRow>
          <AdminRow
            description="Looks up product pictures at Open Food Facts."
            label="Food pictures"
          >
            <OnOff on={system.foodPictures} />
          </AdminRow>
        </AdminRows>
      </AdminSection>

      <AdminSection
        description="What people can connect, and the catalogues Kamille searches."
        title="Services"
      >
        <AdminRows>
          {system.services.map((service) => (
            <AdminRow
              description={serviceText(service)}
              key={service.id}
              label={service.name}
            >
              {service.status === "ready" ? (
                <AdminStatus tone="good">Set up</AdminStatus>
              ) : service.status === "incomplete" ? (
                <AdminStatus tone="careful">Incomplete</AdminStatus>
              ) : (
                <AdminStatus tone="off">Not set up</AdminStatus>
              )}
            </AdminRow>
          ))}
        </AdminRows>
      </AdminSection>
    </AdminPage>
  );
}

function OnOff({ on }: { on: boolean }) {
  return (
    <AdminStatus tone={on ? "good" : "off"}>{on ? "On" : "Off"}</AdminStatus>
  );
}

function mailText({ mode, sender }: AdminSystemData["mail"]): string {
  if (mode === "off") {
    return "People can’t reset a password or sign up on their own without it.";
  }
  return mode === "live"
    ? `Sent from ${sender}.`
    : `Sent from ${sender}, only to the addresses in EMAIL_ALLOWLIST.`;
}

function serviceText({ missing, people, status }: AdminService): string | null {
  if (status === "incomplete") return `Missing: ${missing.join(", ")}`;
  if (status === "off" || people === null) return null;
  if (people === 0) return "Nobody connected it yet";
  return people === 1 ? "1 person connected" : `${people} people connected`;
}
