import { useEffect, useState } from "react";

/** True on Apple platforms, after hydration. Picks ⌘ or Ctrl in hints. */
export function useIsMac(): boolean {
  const [isMac, setIsMac] = useState(false);
  useEffect(() => {
    setIsMac(/Mac|iPhone|iPad/.test(navigator.userAgent));
  }, []);
  return isMac;
}
