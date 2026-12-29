/**
 * Client-only wrapper for SSR-safe rendering
 * Prevents hydration issues with chart libraries
 */

import { useEffect, useState } from "react";

export function ClientOnly({
  children,
}: {
  children: React.ReactNode;
}): React.ReactNode {
  const [isClient, setIsClient] = useState(false);

  useEffect(() => {
    setIsClient(true);
  }, []);

  return isClient ? children : null;
}
