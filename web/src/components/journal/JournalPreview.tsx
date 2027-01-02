import { PreviewFrame } from "@/components/explore/PreviewFrame";
import type {
  PreviewTheme,
  PreviewView,
  Take,
} from "@/components/explore/preview-search";
import { SampleDashboard } from "@/components/explore/SampleDashboard";
import { JournalDays } from "@/components/journal/JournalDays";
import { JournalNotebook } from "@/components/journal/JournalNotebook";
import {
  JournalToday,
  LookBack,
} from "@/components/journal/JournalOnDashboard";
import { useJournal } from "@/components/journal/use-journal";

/** One take with its Dashboard parts. Give it `key={take}`. */
export function JournalPreview({
  take,
  theme,
  view,
  day,
}: {
  take: Take;
  theme: PreviewTheme;
  view: PreviewView;
  /** Take B: the day to open. */
  day?: string;
}) {
  const state = useJournal(take);
  const here = { state, take, theme };
  return (
    <PreviewFrame page="journal" take={take} theme={theme} view={view}>
      {view === "dashboard" ? (
        <SampleDashboard
          below={take === "b" ? <LookBack {...here} /> : undefined}
          inToday={<JournalToday {...here} />}
        />
      ) : take === "a" ? (
        <JournalNotebook state={state} />
      ) : (
        <JournalDays initialDay={day} key={day} state={state} />
      )}
    </PreviewFrame>
  );
}
