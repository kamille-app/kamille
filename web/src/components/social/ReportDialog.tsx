import { Loader2 } from "lucide-react";
import { useId, useState } from "react";
import { toast } from "sonner";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Textarea } from "@/components/ui/textarea";
import {
  REPORT_NOTE_MAX_LENGTH,
  REPORT_REASONS,
  type ReportReason,
  type ReportTarget,
} from "@/lib/reports/model";
import { sendReport } from "@/lib/social/safety-client";

const TITLES: Record<ReportTarget["type"], (name: string) => string> = {
  person: (name) => `Report ${name}`,
  post: (name) => `Report ${name}'s post`,
  comment: (name) => `Report ${name}'s comment`,
};

/**
 * The form for reporting a person, a post or a comment. It starts empty each
 * time, so show it only while it is open.
 */
export function ReportDialog({
  target,
  displayName,
  onClose,
  onBlocked,
}: {
  target: ReportTarget;
  /** Whose it is. */
  displayName: string;
  onClose: () => void;
  /** The report also blocked the person. */
  onBlocked: () => void;
}) {
  const id = useId();
  const [reason, setReason] = useState<ReportReason | null>(null);
  const [note, setNote] = useState("");
  const [alsoBlock, setAlsoBlock] = useState(true);
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const submit = async (event: React.FormEvent) => {
    event.preventDefault();
    if (!reason || pending) {
      return;
    }
    setPending(true);
    setFailure(null);
    try {
      const { alreadyReported } = await sendReport({
        target,
        reason,
        note: note.trim() || null,
        alsoBlock,
      });
      toast.success(
        alreadyReported
          ? "You already reported this"
          : "Report sent. Thank you.",
        alsoBlock ? { description: `You blocked ${displayName}` } : undefined
      );
      onClose();
      if (alsoBlock) {
        onBlocked();
      }
    } catch (error) {
      setPending(false);
      setFailure(
        error instanceof Error ? error.message : "Couldn't send the report"
      );
    }
  };

  return (
    <Dialog
      onOpenChange={(open) => {
        if (!open && !pending) {
          onClose();
        }
      }}
      open
    >
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <form className="grid gap-5" onSubmit={submit}>
          <DialogHeader>
            <DialogTitle className="break-words pr-6 leading-tight">
              {TITLES[target.type](displayName)}
            </DialogTitle>
            <DialogDescription>
              An admin will look at it. Kamille's admins can see who sent a
              report. Nobody else is told.
            </DialogDescription>
          </DialogHeader>

          <fieldset className="grid gap-1">
            <legend className="mb-1 font-medium text-sm">
              Why are you reporting this?
            </legend>
            {REPORT_REASONS.map((option) => (
              <label
                className="flex min-h-11 cursor-pointer items-center gap-3 rounded-xl px-2 text-sm hover:bg-accent sm:min-h-9"
                key={option.id}
              >
                <input
                  checked={reason === option.id}
                  className="size-4 shrink-0 accent-primary"
                  name={`${id}-reason`}
                  onChange={() => setReason(option.id)}
                  type="radio"
                  value={option.id}
                />
                {option.label}
              </label>
            ))}
          </fieldset>

          <div className="grid gap-2">
            <Label htmlFor={`${id}-note`}>Anything to add? (optional)</Label>
            <Textarea
              id={`${id}-note`}
              maxLength={REPORT_NOTE_MAX_LENGTH}
              onChange={(event) => setNote(event.target.value)}
              rows={3}
              value={note}
            />
            {note.length > REPORT_NOTE_MAX_LENGTH - 200 ? (
              <p className="text-muted-foreground text-xs">
                {note.length}/{REPORT_NOTE_MAX_LENGTH} characters
              </p>
            ) : null}
          </div>

          <div className="flex items-start justify-between gap-4">
            <div className="grid min-w-0 gap-1">
              <Label className="break-words" htmlFor={`${id}-block`}>
                Also block {displayName}
              </Label>
              <p className="text-muted-foreground text-xs">
                You won't see each other in Kamille any more.
              </p>
            </div>
            <Switch
              checked={alsoBlock}
              id={`${id}-block`}
              onCheckedChange={setAlsoBlock}
            />
          </div>

          {failure ? (
            <p className="text-destructive text-sm" role="alert">
              {failure}
            </p>
          ) : null}

          <DialogFooter>
            <Button
              disabled={pending}
              onClick={onClose}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
            <Button disabled={!reason || pending} type="submit">
              {pending ? (
                <>
                  <Loader2 className="animate-spin" />
                  Sending…
                </>
              ) : (
                "Send report"
              )}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
