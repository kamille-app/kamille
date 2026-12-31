import { Loader2 } from "lucide-react";
import { type FormEvent, type ReactNode, useId, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";

export type NewAccount = {
  firstName: string;
  lastName: string;
  username: string;
  email: string;
  password: string;
};

/** The same fields and limits as `kamille users create`. */
export function AddAccountDialog({
  open,
  onOpenChange,
  onAdd,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdd: (account: NewAccount) => Promise<unknown>;
}) {
  return (
    <FormDialog
      description="Kamille sends no email about this. Check the address with its owner first, then give them the password yourself. They can change it in Settings."
      onOpenChange={onOpenChange}
      onSubmit={(fields) =>
        onAdd({
          firstName: fields.get("firstName")!.trim(),
          lastName: fields.get("lastName")!.trim(),
          username: fields.get("username")!,
          email: fields.get("email")!.trim(),
          password: fields.get("password")!,
        })
      }
      open={open}
      submitLabel="Add account"
      title="Add an account"
    >
      <div className="grid grid-cols-2 gap-4">
        <Field autoComplete="off" label="First name" name="firstName" />
        <Field autoComplete="off" label="Last name" name="lastName" />
      </div>
      <Field
        autoCapitalize="none"
        autoComplete="off"
        hint="3 to 30 small letters, numbers, hyphens or underscores."
        label="Username"
        name="username"
        pattern="[a-z0-9_\-]{3,30}"
      />
      <Field autoComplete="off" label="Email" name="email" type="email" />
      <PasswordField />
    </FormDialog>
  );
}

export function PasswordField() {
  return (
    <Field
      autoComplete="new-password"
      hint="At least 8 characters."
      label="Password"
      maxLength={128}
      minLength={8}
      name="password"
      type="password"
    />
  );
}

/** A dialog with one form that stays open and says why if it fails. */
export function FormDialog({
  open,
  onOpenChange,
  onSubmit,
  title,
  description,
  submitLabel,
  children,
}: {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSubmit: (fields: Map<string, string>) => Promise<unknown>;
  title: string;
  description: string;
  submitLabel: string;
  children: ReactNode;
}) {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const change = (next: boolean) => {
    if (pending) return;
    setFailure(null);
    onOpenChange(next);
  };

  const submit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const fields = new Map<string, string>();
    new FormData(event.currentTarget).forEach((value, key) => {
      fields.set(key, String(value));
    });
    setPending(true);
    setFailure(null);
    try {
      await onSubmit(fields);
      onOpenChange(false);
    } catch (error) {
      setFailure(error instanceof Error ? error.message : "Request failed");
    } finally {
      setPending(false);
    }
  };

  return (
    <Dialog onOpenChange={change} open={open}>
      <DialogContent className="max-h-[calc(100dvh-2rem)] overflow-y-auto">
        <form className="grid gap-4" onSubmit={submit}>
          <DialogHeader>
            <DialogTitle>{title}</DialogTitle>
            <DialogDescription>{description}</DialogDescription>
          </DialogHeader>
          {children}
          {failure ? (
            <p className="text-destructive text-sm" role="alert">
              {failure}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              disabled={pending}
              onClick={() => change(false)}
              type="button"
              variant="outline"
            >
              Cancel
            </Button>
            <Button disabled={pending} type="submit">
              {pending ? (
                <Loader2 aria-hidden className="animate-spin" />
              ) : null}
              {submitLabel}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

function Field({
  label,
  hint,
  ...input
}: {
  label: string;
  hint?: string;
  name: string;
} & React.ComponentProps<"input">) {
  const id = useId();
  return (
    <div className="grid content-start gap-2">
      <Label htmlFor={id}>{label}</Label>
      <Input
        aria-describedby={hint ? `${id}-hint` : undefined}
        id={id}
        required
        {...input}
      />
      {hint ? (
        <p className="text-muted-foreground text-xs" id={`${id}-hint`}>
          {hint}
        </p>
      ) : null}
    </div>
  );
}
