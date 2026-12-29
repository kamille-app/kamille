import { polylineToSvgPath } from "@/lib/geo/polyline-svg-path";

type RoutePreviewProps = {
  polyline: string | null | undefined;
  className?: string;
  /** Accessible label for the preview. */
  label?: string;
};

const STROKE = "#fc4c02";
const WIDTH = 160;
const HEIGHT = 72;

/**
 * Lightweight non-interactive SVG polyline for feed cards.
 * Avoids spinning up MapLibre per card.
 */
export function RoutePreview({
  polyline,
  className,
  label = "Route preview",
}: RoutePreviewProps) {
  if (!polyline?.trim()) return null;

  const path = polylineToSvgPath(polyline, {
    width: WIDTH,
    height: HEIGHT,
    padding: 8,
  });
  if (!path) return null;

  return (
    <div
      className={`overflow-hidden rounded-md border border-border/60 bg-muted/40 ${className ?? ""}`}
    >
      <svg
        aria-label={label}
        className="block h-16 w-full"
        preserveAspectRatio="xMidYMid meet"
        role="img"
        viewBox={`0 0 ${path.width} ${path.height}`}
      >
        <title>{label}</title>
        <path
          d={path.d}
          fill="none"
          stroke={STROKE}
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeOpacity={0.9}
          strokeWidth={2.25}
        />
      </svg>
    </div>
  );
}
