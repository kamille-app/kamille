import { cn } from "@/lib/utils";

const PETAL_TURNS = [0, 45, 90, 135, 180, 225, 270, 315] as const;

export function KamilleMark({
  className,
  ...props
}: React.SVGProps<SVGSVGElement>) {
  return (
    <svg
      {...props}
      aria-hidden="true"
      className={cn("size-8 shrink-0", className)}
      data-slot="kamille-mark"
      fill="none"
      height={32}
      viewBox="0 0 32 32"
      width={32}
    >
      <rect width="32" height="32" rx="8" fill="#4F6AF0" />
      <g transform="translate(16 16)">
        {PETAL_TURNS.map((turn) => (
          <ellipse
            key={turn}
            cx="0"
            cy="-6.6"
            fill="#FFFFFF"
            rx="2.35"
            ry="4.6"
            transform={`rotate(${turn})`}
          />
        ))}
        <circle cx="0" cy="0" r="3.6" fill="#FACC15" />
        <circle
          cx="0"
          cy="0"
          r="3.6"
          stroke="#F59E0B"
          strokeOpacity="0.45"
          strokeWidth="0.6"
        />
      </g>
    </svg>
  );
}
