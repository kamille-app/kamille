import { type ComponentType, useEffect, useState } from "react";
import type { ToasterProps } from "sonner";
import { useAuth } from "@/lib/auth/use-auth";

type Area = ComponentType<ToasterProps>;

/** Kept outside the component, which signing out removes for a moment. */
let loaded: Area | null = null;

/**
 * Where short messages appear. A visitor gets none before doing something, so
 * this loads after sign-in, or with the first press or key. `toast` keeps a
 * message that is sent before this is here.
 */
export function ToastArea() {
  const signedIn = useAuth().user !== null;
  const [Loaded, setLoaded] = useState<Area | null>(() => loaded);

  useEffect(() => {
    if (Loaded) return;
    const load = () => {
      import("sonner").then(
        ({ Toaster }) => {
          loaded = Toaster;
          setLoaded(() => Toaster);
        },
        // Not worth the page. The next press tries again.
        () => {}
      );
    };
    if (signedIn) load();
    window.addEventListener("pointerdown", load);
    window.addEventListener("keydown", load);
    return () => {
      window.removeEventListener("pointerdown", load);
      window.removeEventListener("keydown", load);
    };
  }, [Loaded, signedIn]);

  return Loaded ? <Loaded closeButton richColors /> : null;
}
