import { Loader2 } from "lucide-react";
import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";

export type ConfirmActionRequest = {
  title: string;
  description: string;
  confirmLabel: string;
  pendingLabel: string;
  onConfirm: () => Promise<unknown>;
};

function errorMessage(error: unknown): string {
  if (error instanceof Error && error.message) {
    return error.message;
  }
  return "Request failed";
}

export function ConfirmActionDialog({
  request,
  onClose,
}: {
  request: ConfirmActionRequest | null;
  onClose: () => void;
}) {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const pendingRef = useRef(false);
  const shown = useRef(request);
  if (request) {
    shown.current = request;
  }
  const copy = request ?? shown.current;

  const close = () => {
    if (pendingRef.current) {
      return;
    }
    setFailure(null);
    onClose();
  };

  const confirm = async () => {
    if (!request || pendingRef.current) {
      return;
    }
    pendingRef.current = true;
    setPending(true);
    setFailure(null);
    try {
      await request.onConfirm();
      pendingRef.current = false;
      setPending(false);
      setFailure(null);
      onClose();
    } catch (error) {
      pendingRef.current = false;
      setPending(false);
      setFailure(errorMessage(error));
    }
  };

  return (
    <Dialog
      onOpenChange={(next) => {
        if (!next) {
          close();
        }
      }}
      open={request !== null}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{copy?.title}</DialogTitle>
          <DialogDescription>{copy?.description}</DialogDescription>
        </DialogHeader>
        {failure ? (
          <p className="text-destructive text-sm" role="alert">
            {failure}
          </p>
        ) : null}
        <DialogFooter>
          <Button
            disabled={pending}
            onClick={close}
            type="button"
            variant="outline"
          >
            Cancel
          </Button>
          <Button
            disabled={pending || !request}
            onClick={() => {
              void confirm();
            }}
            type="button"
            variant="destructive"
          >
            {pending ? (
              <>
                <Loader2 className="animate-spin" />
                {copy?.pendingLabel}
              </>
            ) : (
              copy?.confirmLabel
            )}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
