import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Upload } from "lucide-react";
import { useEffect, useState } from "react";
import {
  ReadingRequestError,
  readingFetch,
  uploadGoodreadsExport,
} from "@/components/books/api";
import type { SearchHit } from "@/components/books/model";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  hardcoverLibrarySentence,
  type GoodreadsPreview,
  type GoodreadsPreviewCounts,
  type GoodreadsPreviewRow,
} from "@/lib/reading/goodreads-plan";

type ImportStatus = {
  id: string;
  status: "preview" | "running" | "done" | "failed";
  /** The books are still being looked up. */
  isMatching: boolean;
  progress: {
    total: number;
    done: number;
    imported: number;
    already: number;
    unmatched: number;
    invalid: number;
    failed: number;
  };
  summary:
    | (ImportStatus["progress"] & {
        failures: { rowNumber: number; title: string; reason: string }[];
      })
    | null;
  /** The rows, from when the books are found until the import starts. */
  preview?: GoodreadsPreview | null;
};

const KIND_LABEL = {
  new: "New",
  already: "On shelf",
  unmatched: "Unmatched",
  invalid: "Skipped",
} as const;

export function GoodreadsImport() {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [preview, setPreview] = useState<GoodreadsPreview | null>(null);
  const [phase, setPhase] = useState<
    "choose" | "matching" | "preview" | "running" | "done"
  >("choose");
  /** Not one from the app, or from before the page was loaded again. */
  const [isFromHere, setIsFromHere] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [finding, setFinding] = useState<number | null>(null);
  const [hits, setHits] = useState<SearchHit[]>([]);
  const [findError, setFindError] = useState<string | null>(null);

  const isWaiting = phase === "matching" || phase === "running";
  const progress = useQuery({
    queryKey: [
      "reading",
      "import",
      preview?.id,
      phase === "matching" ? "match" : "save",
    ],
    enabled: open && isWaiting && preview != null,
    queryFn: () =>
      readingFetch<ImportStatus>(`/api/reading/imports/${preview?.id}`),
    refetchInterval: (query) => {
      const status = query.state.data;
      return status?.isMatching
        ? 1000
        : status?.status === "running"
          ? 500
          : false;
    },
  });

  useEffect(() => {
    if (!open) {
      return;
    }
    let cancel = false;
    void (async () => {
      try {
        const body = await readingFetch<{ import: ImportStatus | null }>(
          "/api/reading/imports"
        );
        if (cancel || !body.import) {
          return;
        }
        if (body.import.status === "failed") {
          setError(stoppedMessage(body.import.summary));
          setPhase("choose");
          return;
        }
        setPreview(statusPreview(body.import));
        setIsFromHere(false);
        setPhase(body.import.status === "running" ? "running" : "matching");
      } catch {
        // A new upload is still offered when this lookup fails.
      }
    })();
    return () => {
      cancel = true;
    };
  }, [open]);

  useEffect(() => {
    if (phase === "matching" && progress.data?.preview) {
      setPreview(progress.data.preview);
      setPhase("preview");
    }
    if (phase === "matching" && progress.data?.status === "running") {
      // Confirmed in the app or in another tab.
      setPhase("running");
    }
    if (progress.data?.status === "done") {
      setPhase("done");
      void queryClient.invalidateQueries({ queryKey: ["reading", "entries"] });
    }
    if (progress.data?.status === "failed") {
      setError(
        phase === "matching"
          ? "Kamille couldn't look up your books. Choose the file again."
          : stoppedMessage(progress.data.summary)
      );
      setPhase("choose");
    }
  }, [phase, progress.data, queryClient]);

  useEffect(() => {
    if (isWaiting && progress.error) {
      setError(
        progress.error instanceof ReadingRequestError &&
          progress.error.status === 404
          ? "This import is gone. Choose the file again."
          : "Couldn't check the import. Close this and open it again."
      );
    }
  }, [isWaiting, progress.error]);

  function reset() {
    setPreview(null);
    setPhase("choose");
    setError(null);
    setBusy(false);
    setFinding(null);
    setHits([]);
    setFindError(null);
  }

  function close(next: boolean) {
    if (!next && preview && phase === "preview" && isFromHere) {
      void readingFetch(`/api/reading/imports/${preview.id}`, {
        method: "DELETE",
      }).catch(() => undefined);
    }
    setOpen(next);
    if (!next) {
      reset();
    }
  }

  async function upload(file: File) {
    setError(null);
    setBusy(true);
    try {
      const { id } = await uploadGoodreadsExport(file);
      setPreview(emptyPreview(id));
      setIsFromHere(true);
      setPhase("matching");
      setFinding(null);
      setHits([]);
    } catch (uploadError) {
      setError(
        uploadError instanceof ReadingRequestError
          ? uploadError.message
          : "Couldn't read that file."
      );
    } finally {
      setBusy(false);
    }
  }

  async function discard() {
    if (!preview) {
      return;
    }
    setError(null);
    setBusy(true);
    try {
      await readingFetch(`/api/reading/imports/${preview.id}`, {
        method: "DELETE",
      });
      reset();
    } catch (discardError) {
      if (
        discardError instanceof ReadingRequestError &&
        discardError.status === 404
      ) {
        reset();
        return;
      }
      setError("Couldn't stop this import. Try again.");
      setBusy(false);
    }
  }

  async function confirm() {
    if (!preview) {
      return;
    }
    setError(null);
    setBusy(true);
    try {
      await readingFetch(`/api/reading/imports/${preview.id}/confirm`, {
        method: "POST",
      });
      setPhase("running");
    } catch (confirmError) {
      setError(
        confirmError instanceof ReadingRequestError
          ? confirmError.message
          : "Couldn't start the import."
      );
    } finally {
      setBusy(false);
    }
  }

  async function find(row: GoodreadsPreviewRow) {
    setFinding(row.rowNumber);
    setHits([]);
    setFindError(null);
    const query = [row.title, row.author].filter(Boolean).join(" ");
    try {
      const body = await readingFetch<{ results: SearchHit[] }>(
        `/api/reading/search?q=${encodeURIComponent(query)}&source=provider`
      );
      setHits(body.results);
      if (body.results.length === 0) {
        setFindError("No matches in the Hardcover catalog.");
      }
    } catch (searchError) {
      setFindError(
        searchError instanceof ReadingRequestError
          ? searchError.message
          : "Couldn't search Hardcover."
      );
    }
  }

  async function pick(rowNumber: number, hit: SearchHit) {
    if (!preview) {
      return;
    }
    setBusy(true);
    setFindError(null);
    try {
      const body = await readingFetch<{
        counts: GoodreadsPreviewCounts;
        hardcoverAdds: number;
        syncsToHardcover: boolean;
        row: GoodreadsPreviewRow;
      }>(`/api/reading/imports/${preview.id}/match`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          rowNumber,
          hardcoverBookId: hit.hardcoverId,
        }),
      });
      setPreview({
        ...preview,
        counts: body.counts,
        hardcoverAdds: body.hardcoverAdds,
        syncsToHardcover: body.syncsToHardcover,
        rows: preview.rows.map((item) =>
          item.rowNumber === rowNumber ? body.row : item
        ),
      });
      setFinding(null);
      setHits([]);
    } catch (pickError) {
      setFindError(
        pickError instanceof ReadingRequestError
          ? pickError.message
          : "Couldn't use that book."
      );
    } finally {
      setBusy(false);
    }
  }

  const summary = progress.data?.summary;
  const running = progress.data?.progress;

  return (
    <>
      <button
        className="mt-1 inline-flex h-[30px] w-full items-center justify-center gap-[7px] rounded-[8px] border border-border bg-[var(--field)] px-2.5 font-medium text-[12px] text-muted-foreground leading-4 hover:bg-muted hover:text-foreground"
        onClick={() => setOpen(true)}
        type="button"
      >
        <Upload className="size-[13px]" strokeWidth={1.75} />
        Import Goodreads/StoryGraph CSV
      </button>
      <Dialog onOpenChange={close} open={open}>
        <DialogContent className="max-h-[85vh] overflow-y-auto sm:max-w-3xl">
          <DialogHeader>
            <DialogTitle className="font-semibold text-[20px] text-foreground leading-[26px] tracking-[-0.3px]">
              Import your Goodreads or StoryGraph library
            </DialogTitle>
            <DialogDescription className="text-[12.5px] text-muted-foreground leading-5">
              Upload the CSV from Goodreads → My Books → Import and export, or
              from StoryGraph → Manage Account → Export StoryGraph Library.
            </DialogDescription>
          </DialogHeader>

          {phase === "choose" ? (
            <label className="flex h-24 cursor-pointer flex-col items-center justify-center gap-1 rounded-[8px] border border-border bg-[var(--field)] px-3 text-center">
              <span className="font-medium text-[12.5px] text-foreground leading-[18px]">
                {busy ? "Reading the file…" : "Choose a CSV file"}
              </span>
              <span className="text-[12px] text-muted-foreground leading-4">
                Goodreads or StoryGraph library export
              </span>
              <input
                accept=".csv,text/csv"
                aria-label="Goodreads or StoryGraph CSV"
                className="sr-only"
                disabled={busy}
                onChange={(event) => {
                  const file = event.target.files?.[0];
                  if (file) {
                    void upload(file);
                  }
                  event.target.value = "";
                }}
                type="file"
              />
            </label>
          ) : null}

          {phase === "matching" ? (
            <p className="text-[13px] text-foreground leading-5" role="status">
              Looking up your books with Hardcover
              {running && running.total > 0
                ? `: ${running.done.toLocaleString("en-US")} of ${running.total.toLocaleString("en-US")}`
                : ""}
              . A large library takes a few minutes. You can close this and come
              back.
            </p>
          ) : null}

          {preview && phase !== "choose" && phase !== "matching" ? (
            <div className="flex flex-col gap-3">
              <div className="flex flex-wrap gap-1.5">
                <Count label="New" value={preview.counts.new} />
                <Count label="On shelf" value={preview.counts.already} />
                <Count label="Unmatched" value={preview.counts.unmatched} />
                <Count label="Skipped" value={preview.counts.invalid} />
              </div>
              {phase === "preview" ? (
                <p className="text-[12.5px] text-muted-foreground leading-5">
                  {preview.tagsNote}
                </p>
              ) : null}
              {phase === "preview" && preview.syncsToHardcover ? (
                <p className="text-[13px] text-foreground leading-5">
                  {hardcoverLibrarySentence(preview.hardcoverAdds)}
                </p>
              ) : null}
              {phase === "running" ? (
                <p className="text-[13px] text-foreground leading-5">
                  Importing {running?.done ?? 0} of{" "}
                  {running?.total ?? preview.counts.total}
                </p>
              ) : null}
              {phase === "done" && summary ? (
                <p className="text-[13px] text-foreground leading-5">
                  Imported {summary.imported}. Already on your shelf{" "}
                  {summary.already}. Unmatched {summary.unmatched}. Failed{" "}
                  {summary.failed}.
                </p>
              ) : null}
              {phase === "preview" ? (
                <div className="table-surface max-h-80 overflow-auto">
                  <Table className="text-[12px] leading-4">
                    <TableHeader>
                      <TableRow>
                        <TableHead className="text-[12px]">Book</TableHead>
                        <TableHead className="text-[12px]">Shelf</TableHead>
                        <TableHead className="text-[12px]">Rating</TableHead>
                        <TableHead className="text-[12px]">Finished</TableHead>
                        <TableHead className="text-[12px]">Review</TableHead>
                        <TableHead className="text-[12px]" />
                      </TableRow>
                    </TableHeader>
                    <TableBody>
                      {preview.rows.map((row) => (
                        <TableRow key={row.rowNumber}>
                          <TableCell className="whitespace-normal text-[12px]">
                            <div className="font-medium text-foreground">
                              {row.title || "Untitled"}
                            </div>
                            {row.author ? (
                              <div className="text-muted-foreground">
                                {row.author}
                              </div>
                            ) : null}
                            {row.invalidReason ? (
                              <div className="text-destructive">
                                {row.invalidReason}
                              </div>
                            ) : null}
                          </TableCell>
                          <TableCell className="whitespace-normal text-[12px]">
                            <div>{row.shelf ?? "—"}</div>
                            {row.customShelf ? (
                              <div className="text-[11px] text-muted-foreground leading-[15px]">
                                Custom shelf “{row.customShelf}”
                              </div>
                            ) : null}
                          </TableCell>
                          <TableCell className="text-[12px]">
                            {row.rating ?? "—"}
                          </TableCell>
                          <TableCell className="text-[12px]">
                            {row.finishedOn ?? "—"}
                          </TableCell>
                          <TableCell className="text-[12px]">
                            {row.hasReview ? "Yes" : "—"}
                          </TableCell>
                          <TableCell className="text-[12px]">
                            <Badge variant={badgeVariant(row.kind)}>
                              {KIND_LABEL[row.kind]}
                            </Badge>
                            {row.kind === "unmatched" ? (
                              <Button
                                className="mt-1 h-7 px-2 text-[12px]"
                                disabled={busy}
                                onClick={() => {
                                  void find(row);
                                }}
                                size="sm"
                                type="button"
                                variant="outline"
                              >
                                Find
                              </Button>
                            ) : null}
                            {finding === row.rowNumber ? (
                              <div className="mt-1 flex flex-col gap-1">
                                {hits.map((hit) => (
                                  <button
                                    className="text-left text-[12px] text-foreground leading-4 hover:underline"
                                    key={hit.hardcoverId}
                                    onClick={() => {
                                      void pick(row.rowNumber, hit);
                                    }}
                                    type="button"
                                  >
                                    {hit.title}
                                    {hit.authors.length > 0
                                      ? ` · ${hit.authors.join(", ")}`
                                      : ""}
                                  </button>
                                ))}
                                {findError ? (
                                  <p className="text-[12px] text-destructive leading-4">
                                    {findError}
                                  </p>
                                ) : null}
                              </div>
                            ) : null}
                          </TableCell>
                        </TableRow>
                      ))}
                    </TableBody>
                  </Table>
                </div>
              ) : null}
              {phase === "done" && summary && summary.failures.length > 0 ? (
                <ul className="text-[12px] text-muted-foreground leading-4">
                  {summary.failures.map((failure) => (
                    <li key={failure.rowNumber}>
                      {failure.title}: {failure.reason}
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}

          {error ? (
            <p className="text-[12px] text-destructive leading-4" role="alert">
              {error}
            </p>
          ) : null}

          <DialogFooter>
            {phase === "matching" || phase === "preview" ? (
              <Button
                disabled={busy}
                onClick={() => {
                  void discard();
                }}
                type="button"
                variant="outline"
              >
                Choose another file
              </Button>
            ) : null}
            {phase === "preview" && preview ? (
              <Button
                disabled={busy || preview.counts.new === 0}
                onClick={() => {
                  void confirm();
                }}
                type="button"
              >
                {preview.counts.new === 0
                  ? "Nothing new to import"
                  : `Import ${preview.counts.new} ${preview.counts.new === 1 ? "book" : "books"}`}
              </Button>
            ) : null}
            {phase === "done" ? (
              <Button
                onClick={() => close(false)}
                type="button"
                variant="outline"
              >
                Close
              </Button>
            ) : null}
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </>
  );
}

function stoppedMessage(summary: ImportStatus["summary"]): string {
  if (!summary) {
    return "The import stopped before it finished. You can start over.";
  }
  return `The import stopped before it finished. Imported ${summary.imported}. Already on your shelf ${summary.already}. Unmatched ${summary.unmatched}. Failed ${summary.failed}. You can start over.`;
}

function statusPreview({ id, progress }: ImportStatus): GoodreadsPreview {
  const { total, already, unmatched, invalid } = progress;
  return {
    ...emptyPreview(id),
    counts: { total, new: 0, already, unmatched, invalid },
  };
}

function emptyPreview(id: string): GoodreadsPreview {
  return {
    id,
    counts: { total: 0, new: 0, already: 0, unmatched: 0, invalid: 0 },
    hardcoverAdds: 0,
    syncsToHardcover: false,
    tagsNote: "",
    rows: [],
  };
}

function Count({ label, value }: { label: string; value: number }) {
  return (
    <Badge variant="outline">
      {value} {label}
    </Badge>
  );
}

function badgeVariant(
  kind: GoodreadsPreviewRow["kind"]
): "default" | "secondary" | "outline" | "destructive" {
  if (kind === "new") {
    return "default";
  }
  if (kind === "already") {
    return "secondary";
  }
  if (kind === "invalid") {
    return "destructive";
  }
  return "outline";
}
