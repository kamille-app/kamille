import { Check, Plus } from "lucide-react";
import type { ReactNode } from "react";
import { itemDetail, itemName } from "@/components/nutrition/add-food";
import { foodIconFor } from "@/components/nutrition/food-icon";
import type { AddFoodItem } from "@/components/nutrition/types";
import { Button } from "@/components/ui/button";

/**
 * A food or quick add in Add food, with the amount it was last logged in. The
 * row opens it; its + picks it, to be logged together with others.
 */
export function AddFoodRow({
  item,
  picked,
  onOpen,
  onPick,
}: {
  item: AddFoodItem;
  picked: boolean;
  onOpen: () => void;
  onPick: () => void;
}) {
  const name = itemName(item);
  const Icon = foodIconFor(name);
  return (
    <li className="flex items-center gap-1 pr-1">
      <button
        className="flex min-w-0 flex-1 items-center gap-3 rounded-xl px-2 py-1.5 text-left hover:bg-muted focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
        onClick={onOpen}
        type="button"
      >
        <span className="flex size-10 shrink-0 items-center justify-center rounded-md bg-muted text-muted-foreground">
          <Icon aria-hidden="true" className="size-[18px]" strokeWidth={1.5} />
        </span>
        <span className="min-w-0 flex-1">
          <span className="block truncate text-sm">{name}</span>
          <span className="block truncate text-muted-foreground text-xs">
            {itemDetail(item)}
          </span>
        </span>
      </button>
      <Button
        aria-label={picked ? `Take out ${name}` : `Pick ${name}`}
        aria-pressed={picked}
        className="relative size-9 text-primary after:absolute after:-inset-1 aria-pressed:text-primary-foreground"
        onClick={onPick}
        size="icon"
        type="button"
        variant={picked ? "default" : "outline"}
      >
        {picked ? <Check /> : <Plus />}
      </Button>
    </li>
  );
}

/** A heading with its rows. */
export function AddFoodSection({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) {
  return (
    <section aria-label={title}>
      <h3 className="px-2 pt-2 pb-1 font-medium text-muted-foreground text-xs">
        {title}
      </h3>
      <ul>{children}</ul>
    </section>
  );
}
