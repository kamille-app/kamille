type SampleRotationBarProps = {
  durationMs: number;
  /** Remounts the fill so the next item starts from empty. */
  cycleKey: number;
  /** The fill animation is mounted (running or held). */
  animate: boolean;
  /** Freeze the fill where it is. */
  paused: boolean;
  /** The visitor took over. Fade the bar without collapsing its space. */
  stopped: boolean;
  onCycleEnd: () => void;
};

export function SampleRotationBar({
  durationMs,
  cycleKey,
  animate,
  paused,
  stopped,
  onCycleEnd,
}: SampleRotationBarProps) {
  const fillClass = animate
    ? paused
      ? "sample-rotation-fill is-animated is-paused"
      : "sample-rotation-fill is-animated"
    : "sample-rotation-fill";

  return (
    <div
      aria-hidden
      className={stopped ? "sample-rotation is-stopped" : "sample-rotation"}
    >
      <div className="sample-rotation-track">
        <div
          key={cycleKey}
          className={fillClass}
          style={{ animationDuration: `${durationMs}ms` }}
          onAnimationEnd={(event) => {
            if (event.target !== event.currentTarget) return;
            onCycleEnd();
          }}
        />
      </div>
    </div>
  );
}
