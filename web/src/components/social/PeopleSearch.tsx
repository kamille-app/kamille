import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Search } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import { FriendPersonRow } from "@/components/social/FriendPersonRow";
import { Input } from "@/components/ui/input";
import type { Relationship } from "@/lib/social/friend-client";

/** Matches the server's minimum, so one letter doesn't list everyone. */
const MIN_QUERY_LENGTH = 2;
const SEARCH_DELAY_MS = 250;

/** What someone typed: no leading @, single spaces, trimmed. */
export function normalizeQuery(value: string): string {
  return value.trim().replace(/^@+/, "").replace(/\s+/g, " ");
}

type FoundPerson = {
  user: {
    id: string;
    username: string;
    displayName: string;
    avatarUrl: string | null;
  };
  settings: { visibility: "public" | "private" };
  viewerState: {
    isOwner: boolean;
    relationship: Relationship;
  };
};

/** People whose name or username is close to the query, best first. */
async function searchPeople(query: string): Promise<FoundPerson[]> {
  const response = await fetch(
    `/api/social/search?q=${encodeURIComponent(query)}`
  );
  if (!response.ok) {
    throw new Error("Failed to search people");
  }
  const body: { people: FoundPerson[] } = await response.json();
  return body.people;
}

/**
 * Search by name or username, typos allowed, and the rows that come back.
 * The Feed's empty state and the friends list both use this.
 */
export function PeopleSearch({
  onQueryChange,
  onOpenProfile,
}: {
  /** The debounced query, so a list can tell when results are showing. */
  onQueryChange?: (query: string) => void;
  /** Called when a result is opened, so a dialog can close. */
  onOpenProfile?: () => void;
}) {
  const [value, setValue] = useState("");
  const [query, setQuery] = useState("");

  const typed = normalizeQuery(value);
  useEffect(() => {
    const timer = setTimeout(() => setQuery(typed), SEARCH_DELAY_MS);
    return () => clearTimeout(timer);
  }, [typed]);

  useEffect(() => {
    onQueryChange?.(query);
  }, [onQueryChange, query]);

  const searching = query.length >= MIN_QUERY_LENGTH;
  const results = useQuery({
    queryKey: ["people-search", query],
    queryFn: () => searchPeople(query),
    enabled: searching,
    placeholderData: keepPreviousData,
    retry: false,
  });

  const onSubmit = (event: FormEvent) => {
    event.preventDefault();
    setQuery(typed);
  };

  return (
    <div className="flex flex-col gap-4">
      <form onSubmit={onSubmit} role="search">
        <div className="relative">
          <Search
            aria-hidden
            className="pointer-events-none absolute inset-y-0 left-3 my-auto size-4 text-muted-foreground"
          />
          <Input
            aria-label="Name or username"
            autoCapitalize="none"
            autoComplete="off"
            autoCorrect="off"
            className="pl-9"
            enterKeyHint="search"
            id="friends-search"
            onChange={(event) => setValue(event.target.value)}
            placeholder="Name or username"
            spellCheck={false}
            type="search"
            value={value}
          />
        </div>
      </form>
      {searching && (
        <SearchResults
          error={results.isError}
          loading={results.isLoading}
          onOpenProfile={onOpenProfile}
          people={results.data}
          query={query}
        />
      )}
    </div>
  );
}

function SearchResults({
  query,
  people,
  loading,
  error,
  onOpenProfile,
}: {
  query: string;
  people: FoundPerson[] | undefined;
  loading: boolean;
  error: boolean;
  onOpenProfile?: () => void;
}) {
  if (loading) {
    return (
      <p aria-live="polite" className="text-muted-foreground text-sm">
        Searching…
      </p>
    );
  }
  if (error) {
    return (
      <p aria-live="polite" className="text-destructive text-sm">
        Couldn't search right now. Please try again.
      </p>
    );
  }
  if (!people || people.length === 0) {
    return (
      <p aria-live="polite" className="text-muted-foreground text-sm">
        No one on Kamille matches “{query}”. Try their full name or check the
        spelling with them.
      </p>
    );
  }
  return (
    <ul aria-label="People" aria-live="polite" className="flex flex-col gap-2">
      {people.map((person) => (
        <li key={person.user.id}>
          <FriendPersonRow
            isPrivate={person.settings.visibility !== "public"}
            onOpenProfile={onOpenProfile}
            person={{
              userId: person.user.id,
              username: person.user.username,
              displayName: person.user.displayName,
              avatarUrl: person.user.avatarUrl,
            }}
            relationship={person.viewerState.relationship}
          />
        </li>
      ))}
    </ul>
  );
}
