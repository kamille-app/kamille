import type { ReactNode } from "react";

/** The palettes of `landscape.css`, shared with the hero. */
export type Sky =
  "river" | "dawn" | "gym" | "bike" | "rest" | "trail" | "walk" | "lifting";

const LAND = {
  hills: {
    far: "M0 128C70 88 130 60 196 84S318 132 392 82 520 40 600 74V260H0Z",
    mid: "M0 172C92 128 186 126 282 158S470 176 600 118V260H0Z",
    front: "M0 226C120 188 238 196 340 214S520 220 600 190V260H0Z",
  },
  peaks: {
    far: "M0 150 78 84 118 112 204 34 268 104 318 74 402 140 486 62 600 146V260H0Z",
    mid: "M0 186C82 150 150 176 236 150S420 136 600 174V260H0Z",
    front: "M0 214C96 226 196 190 318 204S500 232 600 208V260H0Z",
  },
  roofs: {
    far: "M0 120C140 84 270 108 380 92S540 78 600 96V260H0Z",
    mid: "M0 260V150H34V128L56 110 78 128V150H112V118H150V142H188V104H206V92H216V104H238V150H282V130L306 112 330 130V150H372V120H414V146H452V98H494V140H530V124L552 108 574 124V140H600V260Z",
    front: "M0 222C110 206 230 214 330 208S510 200 600 214V260H0Z",
  },
} as const;

/** A drawn landscape with one sample card standing in front of it. */
export function TourScene({
  sky,
  land,
  label,
  children,
}: {
  sky: Sky;
  land: keyof typeof LAND;
  /** What the drawing shows. Its parts are not read out one by one. */
  label: string;
  children: ReactNode;
}) {
  const { far, mid, front } = LAND[land];
  return (
    <div aria-label={label} className="tour-scene" data-sky={sky} role="img">
      <svg
        className="tour-land"
        fill="none"
        preserveAspectRatio="none"
        viewBox="0 0 600 260"
      >
        <path d={far} fill="var(--far)" opacity=".7" />
        <path d={mid} fill="var(--mid)" />
        <path d={front} fill="var(--front)" />
      </svg>
      {children}
    </div>
  );
}
