import { Search as SearchIcon, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { markWords } from "@/lib/journal/journal";

export function JournalSearch({
  value,
  onChange,
  placeholder,
}: {
  value: string;
  onChange: (query: string) => void;
  placeholder: string;
}) {
  return (
    <div className="relative min-w-0 flex-1" role="search">
      <SearchIcon
        aria-hidden="true"
        className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground"
      />
      <Input
        aria-label="Search your notes"
        className="h-10 px-9"
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        value={value}
      />
      {value ? (
        <Button
          aria-label="Clear search"
          className="absolute top-1 right-1"
          onClick={() => onChange("")}
          size="icon-sm"
          type="button"
          variant="ghost"
        >
          <X />
        </Button>
      ) : null}
    </div>
  );
}

/** The text with the searched words marked. */
export function Marked({ text, query }: { text: string; query: string }) {
  let at = 0;
  return markWords(text, query).map(({ text: piece, found }) => {
    const key = at;
    at += piece.length;
    return found ? (
      <mark className="rounded-[3px] bg-primary/25 text-inherit" key={key}>
        {piece}
      </mark>
    ) : (
      <span key={key}>{piece}</span>
    );
  });
}
