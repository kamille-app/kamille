import { Ellipsis } from "lucide-react";
import type { ReactNode } from "react";
import { shortHour } from "@/components/nutrition/timeline";
import { Button } from "@/components/ui/button";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";

/** What can be done with one hour of the food log. */
export function HourMenu({
  hour,
  onAdd,
  children,
}: {
  hour: number;
  onAdd: () => void;
  /** What else the hour offers, like copying its food. */
  children?: ReactNode;
}) {
  return (
    <DropdownMenu modal={false}>
      <DropdownMenuTrigger asChild>
        <Button
          aria-label={`More for ${shortHour(hour)}`}
          className="text-muted-foreground"
          size="icon-sm"
          type="button"
          variant="ghost"
        >
          <Ellipsis />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-44">
        <DropdownMenuItem onSelect={onAdd}>
          {`Add food at ${shortHour(hour)}`}
        </DropdownMenuItem>
        {children ? (
          <>
            <DropdownMenuSeparator />
            {children}
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
