import { Fragment, useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Separator } from "@/components/ui/separator";
import { Switch } from "@/components/ui/switch";
import authClient from "@/lib/auth/auth-client";
import {
  IN_APP_KEYS,
  isSummaryCadence,
  type InAppNotificationKey,
  type NotificationKey,
  type NotificationPreferencePatch,
  type NotificationPreferences,
  type SummaryCadence,
  type SummaryFlags,
  type SummaryPeriod,
} from "@/lib/notifications/preferences";

const ROWS: Array<{
  key: InAppNotificationKey;
  email?: boolean;
  id: string;
  inAppId: string;
  label: string;
  description: string;
}> = [
  {
    key: "follows",
    email: true,
    id: "email-friends",
    inAppId: "in-app-friends",
    label: "Friends",
    description:
      "When someone accepts your friend request. Emails also cover new friend requests.",
  },
  {
    key: "likes",
    email: true,
    id: "email-likes",
    inAppId: "in-app-likes",
    label: "Likes on your activities",
    description: "When someone likes one of your activities.",
  },
  {
    key: "comments",
    email: true,
    id: "email-comments",
    inAppId: "in-app-comments",
    label: "Comments on your activities",
    description: "When someone comments on one of your activities.",
  },
  {
    key: "syncFailures",
    email: true,
    id: "email-sync-failures",
    inAppId: "in-app-sync-failures",
    label: "Sync failures",
    description: "When an integration sync fails.",
  },
  {
    key: "checkInReady",
    email: true,
    id: "email-check-in",
    inAppId: "in-app-check-in",
    label: "Weekly check-in",
    description: "When your weekly nutrition check-in is ready to review.",
  },
  {
    key: "followRequests",
    id: "in-app-friend-requests",
    inAppId: "in-app-friend-requests",
    label: "Friend requests",
    description: "When someone sends you a friend request.",
  },
  {
    key: "reconnectNeeded",
    id: "in-app-reconnect",
    inAppId: "in-app-reconnect",
    label: "Reconnect an integration",
    description: "When an integration needs to be connected again.",
  },
  {
    key: "importFinished",
    id: "in-app-import-finished",
    inAppId: "in-app-import-finished",
    label: "Import finished",
    description: "When a Goodreads, StoryGraph or Letterboxd import finishes.",
  },
];

const SUMMARY_ROWS: Array<{
  cadence: SummaryPeriod;
  id: string;
  label: string;
  when: string;
}> = [
  {
    cadence: "daily",
    id: "summary-daily",
    label: "Daily",
    when: "Every morning, about yesterday",
  },
  {
    cadence: "weekly",
    id: "summary-weekly",
    label: "Weekly",
    when: "Mondays, about the last seven days",
  },
  {
    cadence: "monthly",
    id: "summary-monthly",
    label: "Monthly",
    when: "On the 1st, about last month",
  },
];

function summaryFlagsFrom(
  value: Partial<NotificationPreferences> | null
): SummaryFlags {
  if (value && value.summaries && typeof value.summaries === "object") {
    return {
      daily: value.summaries.daily === true,
      weekly: value.summaries.weekly === true,
      monthly: value.summaries.monthly === true,
    };
  }
  const summary = isSummaryCadence(value?.summary) ? value.summary : "off";
  return {
    daily: summary === "daily",
    weekly: summary === "weekly",
    monthly: summary === "monthly",
  };
}

function firstEnabledPeriod(flags: SummaryFlags): SendPeriod {
  if (flags.daily) {
    return "daily";
  }
  if (flags.weekly) {
    return "weekly";
  }
  if (flags.monthly) {
    return "monthly";
  }
  return "weekly";
}

function normalize(
  value: Partial<NotificationPreferences> | null
): NotificationPreferences {
  const inApp = {
    follows: true,
    likes: true,
    comments: true,
    syncFailures: true,
    followRequests: true,
    reconnectNeeded: true,
    importFinished: true,
    checkInReady: true,
  };
  for (const key of IN_APP_KEYS) {
    if (value?.inApp?.[key] === false) {
      inApp[key] = false;
    }
  }
  const summaries = summaryFlagsFrom(value);
  const enabled = SUMMARY_ROWS.filter((row) => summaries[row.cadence]);
  const summary: SummaryCadence =
    enabled.length === 1 ? enabled[0].cadence : "off";
  return {
    follows: value?.follows !== false,
    likes: value?.likes !== false,
    comments: value?.comments !== false,
    syncFailures: value?.syncFailures !== false,
    checkInReady: value?.checkInReady !== false,
    summary,
    summaries,
    inApp,
  };
}

type SendPeriod = Exclude<SummaryCadence, "off">;

type AccountEmail = { email: string; emailVerified: boolean };

function accountFrom(value: unknown): AccountEmail | null {
  if (typeof value !== "object" || value === null) {
    return null;
  }
  const { email, emailVerified } = value as Record<string, unknown>;
  if (typeof email !== "string" || typeof emailVerified !== "boolean") {
    return null;
  }
  return { email, emailVerified };
}

/**
 * Kamille emails only confirmed addresses. Offer to send the confirmation
 * link when this account's address isn't confirmed yet.
 */
function VerifyEmailNotice({ email }: { email: string }) {
  const [state, setState] = useState<"idle" | "sending" | "sent" | "error">(
    "idle"
  );

  async function resend() {
    setState("sending");
    try {
      const { error } = await authClient.sendVerificationEmail({
        email,
        callbackURL: "/dashboard/settings/notifications",
      });
      setState(error ? "error" : "sent");
    } catch {
      setState("error");
    }
  }

  return (
    <div className="space-y-2 rounded-md border p-4">
      <p className="font-medium text-sm">Confirm your email to get emails</p>
      <p className="text-muted-foreground text-sm">
        Kamille sends summaries and notifications only to confirmed addresses.
        We'll send a confirmation link to {email}.
      </p>
      <div className="flex flex-wrap items-center gap-3">
        <Button
          disabled={state === "sending" || state === "sent"}
          onClick={() => {
            void resend();
          }}
          size="sm"
          type="button"
          variant="outline"
        >
          {state === "sending" ? "Sending..." : "Send confirmation link"}
        </Button>
        {state === "sent" ? (
          <p aria-live="polite" className="text-muted-foreground text-sm">
            Check your inbox for the link.
          </p>
        ) : null}
        {state === "error" ? (
          <p aria-live="polite" className="text-destructive text-sm">
            Couldn't send the link. Try again in a minute.
          </p>
        ) : null}
      </div>
    </div>
  );
}

/** Scheduled summaries that did not arrive: `stopped` when none go out now. */
type SummaryTroubleStatus = "failing" | "stopped";

function SummaryTroubleNotice({
  email,
  status,
}: {
  email: string;
  status: SummaryTroubleStatus;
}) {
  return (
    <div className="space-y-1 rounded-md border p-4" role="status">
      <p className="font-medium text-sm">
        Summary emails aren't reaching {email}
      </p>
      <p className="text-muted-foreground text-sm">
        {status === "stopped"
          ? "The last one came back, so Kamille has stopped sending them. "
          : "Our mail service didn't deliver the last one. "}
        <a
          className="underline underline-offset-4"
          href="/dashboard/settings/account#new-email"
        >
          Change your email
        </a>
        , or use Send now below to try this address again.
      </p>
    </div>
  );
}

const SEND_PERIODS: SendPeriod[] = ["daily", "weekly", "monthly"];

function isSendPeriod(value: string): value is SendPeriod {
  return (SEND_PERIODS as readonly string[]).includes(value);
}

export function NotificationSettings() {
  const [draft, setDraft] = useState<NotificationPreferences | null>(null);
  const [account, setAccount] = useState<AccountEmail | null>(null);
  const [trouble, setTrouble] = useState<SummaryTroubleStatus | null>(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [sendPeriod, setSendPeriod] = useState<SendPeriod>("weekly");
  const [sending, setSending] = useState(false);
  const [sendNotice, setSendNotice] = useState<string | null>(null);
  const [sendError, setSendError] = useState<string | null>(null);
  const sendingRef = useRef(false);

  useEffect(() => {
    let cancelled = false;

    async function load() {
      try {
        const response = await fetch("/api/settings/notifications");
        if (!response.ok) {
          throw new Error("Couldn't load notification settings.");
        }
        const data =
          (await response.json()) as Partial<NotificationPreferences> & {
            account?: unknown;
            summaryTrouble?: unknown;
          };
        if (!cancelled) {
          const next = normalize(data);
          setDraft(next);
          setSendPeriod(firstEnabledPeriod(next.summaries));
          setAccount(accountFrom(data.account));
          setTrouble(
            data.summaryTrouble === "stopped" ||
              data.summaryTrouble === "failing"
              ? data.summaryTrouble
              : null
          );
        }
      } catch {
        if (!cancelled) {
          setError("Couldn't load notification settings.");
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }
    }

    void load();
    return () => {
      cancelled = true;
    };
  }, []);

  async function save(patch: NotificationPreferencePatch) {
    if (!draft || saving) {
      return;
    }
    const previous = draft;
    setDraft({
      ...draft,
      ...patch,
      summaries: { ...draft.summaries, ...patch.summaries },
      inApp: { ...draft.inApp, ...patch.inApp },
    });
    setError(null);
    setSaving(true);
    try {
      const response = await fetch("/api/settings/notifications", {
        method: "PATCH",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch),
      });
      if (!response.ok) {
        throw new Error("Couldn't save this preference.");
      }
      const saved = (await response.json()) as Partial<NotificationPreferences>;
      setDraft(normalize(saved));
      if (patch.summaries) {
        // The server tries the address again after a new choice.
        setTrouble(null);
      }
    } catch {
      setDraft(previous);
      setError("Couldn't save this preference.");
    } finally {
      setSaving(false);
    }
  }

  function chooseSendPeriod(value: string) {
    if (!isSendPeriod(value)) {
      return;
    }
    setSendPeriod(value);
    setSendNotice(null);
    setSendError(null);
  }

  async function sendNow() {
    if (!draft || sendingRef.current) {
      return;
    }
    const period = sendPeriod;
    sendingRef.current = true;
    setSending(true);
    setSendError(null);
    setSendNotice(null);
    try {
      const response = await fetch("/api/notifications/summary", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ period }),
      });
      const data = (await response.json().catch(() => null)) as {
        error?: string;
        empty?: boolean;
        period?: string;
      } | null;
      if (response.status === 429) {
        setSendError(
          data?.error ?? "Wait a moment before sending another summary."
        );
        return;
      }
      if (!response.ok) {
        setSendError(
          typeof data?.error === "string"
            ? data.error
            : "Couldn't send the summary email."
        );
        return;
      }
      if (data?.empty) {
        setSendNotice("Nothing logged for that period.");
        return;
      }
      setTrouble(null);
      const sentPeriod = isSendPeriod(data?.period ?? "")
        ? data?.period
        : period;
      setSendNotice(`Sent your ${sentPeriod} summary.`);
    } catch {
      setSendError("Couldn't send the summary email.");
    } finally {
      sendingRef.current = false;
      setSending(false);
    }
  }

  return (
    <div className="space-y-6">
      <Card>
        <CardHeader className="max-md:block">
          <CardTitle className="max-md:hidden">Notifications</CardTitle>
          <CardDescription>
            Choose what shows up in Kamille and which emails you get. Changes
            save immediately.
          </CardDescription>
        </CardHeader>
        <CardContent className="space-y-6">
          {loading ? (
            <p className="text-muted-foreground text-sm">
              Loading notifications...
            </p>
          ) : null}
          {error ? (
            <p className="text-destructive text-sm" role="alert">
              {error}
            </p>
          ) : null}
          {account && !account.emailVerified ? (
            <VerifyEmailNotice email={account.email} />
          ) : null}
          {draft ? (
            <>
              {ROWS.map((row, index) => (
                <Fragment key={row.key}>
                  {index > 0 ? <Separator /> : null}
                  <div
                    className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between sm:gap-4"
                    data-setting={row.email ? row.id : row.inAppId}
                  >
                    <div className="space-y-0.5">
                      {row.email ? (
                        <Label htmlFor={row.id}>{row.label}</Label>
                      ) : (
                        <Label htmlFor={row.inAppId}>{row.label}</Label>
                      )}
                      <p className="text-muted-foreground text-sm">
                        {row.description}
                      </p>
                    </div>
                    <div className="flex shrink-0 items-center gap-4">
                      <div className="flex items-center gap-2">
                        <span className="text-muted-foreground text-sm">
                          In app
                        </span>
                        <Switch
                          aria-label={`${row.label} in the app`}
                          checked={draft.inApp[row.key]}
                          disabled={saving}
                          id={row.inAppId}
                          onCheckedChange={(checked) => {
                            void save({ inApp: { [row.key]: checked } });
                          }}
                        />
                      </div>
                      {row.email ? (
                        <div className="flex items-center gap-2">
                          <span className="text-muted-foreground text-sm">
                            Email
                          </span>
                          <Switch
                            checked={draft[row.key as NotificationKey]}
                            disabled={saving}
                            id={row.id}
                            onCheckedChange={(checked) => {
                              void save({
                                [row.key]: checked,
                              } as NotificationPreferencePatch);
                            }}
                          />
                        </div>
                      ) : null}
                    </div>
                  </div>
                </Fragment>
              ))}
              <Separator />
              <div
                aria-describedby="summary-email-description"
                aria-labelledby="summary-email-title"
                className="space-y-6"
                data-setting="summary-email"
                id="summary-email"
                role="group"
              >
                <div className="space-y-0.5">
                  <p className="font-medium text-sm" id="summary-email-title">
                    Summary emails
                  </p>
                  <p
                    className="text-muted-foreground text-sm"
                    id="summary-email-description"
                  >
                    Workouts, recovery, and nutrition by email. Daily, weekly,
                    and monthly can be combined. They arrive at 7:00 in your
                    timezone and are all off by default.
                  </p>
                </div>
                {account &&
                trouble &&
                SUMMARY_ROWS.some((row) => draft.summaries[row.cadence]) ? (
                  <SummaryTroubleNotice
                    email={account.email}
                    status={trouble}
                  />
                ) : null}
                {SUMMARY_ROWS.map((row) => (
                  <div
                    className="flex items-center justify-between gap-4"
                    key={row.cadence}
                  >
                    <div className="min-w-0 space-y-0.5">
                      <Label htmlFor={row.id}>{row.label}</Label>
                      <p
                        className="text-muted-foreground text-sm"
                        id={`${row.id}-when`}
                      >
                        {row.when}
                      </p>
                    </div>
                    <Switch
                      aria-describedby={`${row.id}-when`}
                      checked={draft.summaries[row.cadence]}
                      className="shrink-0"
                      disabled={saving}
                      id={row.id}
                      onCheckedChange={(checked) => {
                        void save({ summaries: { [row.cadence]: checked } });
                      }}
                    />
                  </div>
                ))}
                <div className="flex flex-wrap items-center gap-2">
                  <Select
                    disabled={sending}
                    onValueChange={chooseSendPeriod}
                    value={sendPeriod}
                  >
                    <SelectTrigger
                      aria-label="Summary period"
                      className="w-36"
                      id="summary-period"
                    >
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      <SelectItem value="daily">Daily</SelectItem>
                      <SelectItem value="weekly">Weekly</SelectItem>
                      <SelectItem value="monthly">Monthly</SelectItem>
                    </SelectContent>
                  </Select>
                  <Button
                    disabled={sending}
                    onClick={() => {
                      void sendNow();
                    }}
                    size="sm"
                    type="button"
                    variant="outline"
                  >
                    {sending ? "Sending..." : "Send now"}
                  </Button>
                  {sendNotice || sendError ? (
                    <p
                      aria-live="polite"
                      className={
                        sendError
                          ? "w-full text-destructive text-sm"
                          : "w-full text-muted-foreground text-sm"
                      }
                    >
                      {sendError ?? sendNotice}
                    </p>
                  ) : null}
                </div>
              </div>
            </>
          ) : null}
        </CardContent>
      </Card>
    </div>
  );
}
