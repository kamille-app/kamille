import { useEffect, useRef, useState } from "react";
import { useAuth } from "./use-auth";

/**
 * Who this component is for: who is signed in, or was last. A lookup that
 * failed answers "nobody", and a form must not lose its text to that. Another
 * account is a new Dashboard page, so it is never the one before.
 */
export function useLastUser() {
  const { user } = useAuth();
  const last = useRef(user);
  useEffect(() => {
    last.current = user ?? last.current;
  }, [user]);
  return user ?? last.current;
}

/**
 * Whether someone other than the account this component was first drawn for
 * is signed in now. "Nobody" is no other account: the lookup may still be on
 * its way, or have failed.
 */
export function useOtherAccount(): boolean {
  const userId = useAuth().user?.id ?? null;
  const [first, setFirst] = useState(userId);
  if (first === null && userId !== null) {
    setFirst(userId);
  }
  return first !== null && userId !== null && first !== userId;
}
