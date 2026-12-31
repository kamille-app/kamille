import { type FormEvent, useEffect, useId, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import type { LogForm } from "./areas";

type Field = { label: string; placeholder: string; numeric?: boolean };

const FORMS: Record<LogForm, { name: Field; more?: Field; save: string }> = {
  workout: {
    name: { label: "What did you do?", placeholder: "Easy run" },
    more: { label: "Minutes", placeholder: "30", numeric: true },
    save: "Log it",
  },
  food: {
    name: { label: "What did you eat?", placeholder: "Oats with banana" },
    more: { label: "Calories", placeholder: "350", numeric: true },
    save: "Log it",
  },
  task: {
    name: { label: "What needs doing?", placeholder: "Buy oats tomorrow" },
    save: "Add it",
  },
  book: {
    name: { label: "Title", placeholder: "Jane Eyre" },
    save: "Add it",
  },
  film: {
    name: { label: "Title", placeholder: "Sunrise" },
    more: { label: "Stars, up to 5", placeholder: "4", numeric: true },
    save: "Log it",
  },
  friend: {
    name: { label: "Name or username", placeholder: "Sophie" },
    save: "Send request",
  },
};

export type Logged = { form: LogForm; name: string; amount: number | null };

/** "Easy run, 30 min", as the row that takes the form's place says it. */
export function loggedText({ form, name, amount }: Logged): string {
  if (amount === null) return name;
  const unit = {
    workout: " min",
    food: " kcal",
    film: amount === 1 ? " star" : " stars",
  }[form as "workout" | "food" | "film"];
  return unit ? `${name}, ${amount}${unit}` : name;
}

/** The least that makes one entry, right where the step is. */
export function LogOne({
  form,
  onSave,
  onCancel,
}: {
  form: LogForm;
  onSave: (logged: Logged) => void;
  onCancel: () => void;
}) {
  const { name, more, save } = FORMS[form];
  const id = useId();
  const input = useRef<HTMLInputElement>(null);
  const [text, setText] = useState("");
  const [amount, setAmount] = useState("");
  const [missing, setMissing] = useState(false);
  useEffect(() => input.current?.focus(), []);

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!text.trim()) {
      setMissing(true);
      input.current?.focus();
      return;
    }
    const number = Number(amount.replace(",", "."));
    onSave({
      form,
      name: text.trim(),
      amount: more && amount.trim() && number > 0 ? number : null,
    });
  }

  return (
    <form
      className="flex flex-wrap items-end gap-3"
      noValidate
      onKeyDown={(event) => {
        if (event.key === "Escape") onCancel();
      }}
      onSubmit={submit}
    >
      <div className="min-w-0 flex-[3_1_12rem] space-y-1.5">
        <label className="font-medium text-sm" htmlFor={`${id}-name`}>
          {name.label}
        </label>
        <Input
          aria-describedby={missing ? `${id}-missing` : undefined}
          aria-invalid={missing || undefined}
          autoComplete="off"
          id={`${id}-name`}
          onChange={(event) => {
            setText(event.target.value);
            setMissing(false);
          }}
          placeholder={name.placeholder}
          ref={input}
          value={text}
        />
      </div>
      {more ? (
        <div className="min-w-0 flex-[1_1_7rem] space-y-1.5">
          <label className="font-medium text-sm" htmlFor={`${id}-more`}>
            {more.label}
          </label>
          <Input
            autoComplete="off"
            id={`${id}-more`}
            inputMode="decimal"
            onChange={(event) => setAmount(event.target.value)}
            placeholder={more.placeholder}
            value={amount}
          />
        </div>
      ) : null}
      <div className="flex gap-2">
        <Button type="submit">{save}</Button>
        <Button onClick={onCancel} type="button" variant="ghost">
          Cancel
        </Button>
      </div>
      {missing ? (
        <p
          className="basis-full text-destructive text-sm"
          id={`${id}-missing`}
          role="alert"
        >
          Give it a name first.
        </p>
      ) : null}
    </form>
  );
}
