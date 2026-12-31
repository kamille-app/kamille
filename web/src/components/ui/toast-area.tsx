import { useEffect, useState } from "react";
import { useAuth } from "@/lib/auth/use-auth";
import { onDemand } from "@/lib/on-demand";

/** Stays loaded when signing out removes the component for a moment. */
const toaster = onDemand(() => import("sonner").then((file) => file.Toaster));

/**
 * Where short messages appear. A visitor gets none before doing something, so
 * this loads after sign-in, or with the first press or key. `toast` keeps a
 * message that is sent before this is here.
 */
export function ToastArea() {
  const signedIn = useAuth().user !== null;
  const [Loaded, setLoaded] = useState(() => toaster.loaded);

  useEffect(() => {
    if (Loaded) return;
    const load = () => {
      toaster.load().then(
        (Toaster) => setLoaded(() => Toaster),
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
