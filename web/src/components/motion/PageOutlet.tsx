import { Outlet, useLocation } from "@tanstack/react-router";
import { type ComponentType, useEffect, useState } from "react";

/**
 * The current page. The browser fades between pages with view transitions.
 * Browsers without them load the animation library for it after the first
 * page, which then shows without a fade.
 */
export function PageOutlet() {
  const pathname = useLocation({ select: (location) => location.pathname });
  const [Fade, setFade] = useState<ComponentType | null>(null);
  const [shown, setShown] = useState({ pathname, Fade });

  useEffect(() => {
    if ("startViewTransition" in document) return;
    import("./PageFade").then(
      ({ PageFade }) => setFade(() => PageFade),
      // Pages work without the fade.
      () => {}
    );
  }, []);

  // Start only with a new page. Wrapping the open one would start it again
  // and lose what someone typed.
  if (shown.pathname !== pathname) setShown({ pathname, Fade });

  return shown.Fade ? <shown.Fade /> : <Outlet />;
}
