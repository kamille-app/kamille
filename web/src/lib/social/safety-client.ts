/** Browser side of blocking and reporting. No server imports. */
import type { QueryClient } from "@tanstack/react-query";
import type { ReportReason, ReportTarget } from "@/lib/reports/model";
import { FRIEND_QUERY_KEYS } from "@/lib/social/friend-client";

export const BLOCKED_PEOPLE_KEY = ["social", "blocked-people"] as const;

export type BlockedPerson = {
  userId: string;
  username: string | null;
  displayName: string;
  avatarUrl: string | null;
  blockedAt: string;
};

export type BlockedPeoplePage = {
  people: BlockedPerson[];
  nextCursor: string | null;
};

async function send(
  url: string,
  method: "POST" | "DELETE",
  content: unknown,
  failure: string
): Promise<unknown> {
  const response = await fetch(url, {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(content),
  });
  if (!response.ok) {
    const answer = await response.json().catch(() => ({}));
    throw new Error(
      response.status < 500 && typeof answer.error === "string"
        ? answer.error
        : failure
    );
  }
  return response.json();
}

export async function blockPerson(userId: string): Promise<void> {
  await send(
    "/api/social/blocks",
    "POST",
    { userId },
    "Couldn't block this person"
  );
}

export async function unblockPerson(userId: string): Promise<void> {
  await send(
    "/api/social/blocks",
    "DELETE",
    { userId },
    "Couldn't unblock this person"
  );
}

export async function sendReport(input: {
  target: ReportTarget;
  reason: ReportReason;
  note: string | null;
  alsoBlock: boolean;
}): Promise<{ alreadyReported: boolean }> {
  return (await send(
    "/api/social/reports",
    "POST",
    input,
    "Couldn't send the report"
  )) as { alreadyReported: boolean };
}

export async function fetchBlockedPeople(
  cursor: string | null
): Promise<BlockedPeoplePage> {
  const query = cursor ? `?${new URLSearchParams({ cursor })}` : "";
  const response = await fetch(`/api/social/blocks${query}`);
  if (!response.ok) {
    throw new Error("Couldn't load the people you blocked");
  }
  return response.json();
}

/** Loads everything again that can show the person, or stop showing them. */
export async function refreshAfterBlock(
  queryClient: QueryClient
): Promise<void> {
  await Promise.all(
    [...FRIEND_QUERY_KEYS, ["comments"], BLOCKED_PEOPLE_KEY].map((queryKey) =>
      queryClient.invalidateQueries({ queryKey: [...queryKey] })
    )
  );
}
