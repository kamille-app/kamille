import { createContext, useContext } from "react";
import type { IntegrationId } from "@/integrations/category-config";

// Standalone previews render without a session. The live dashboard always
// supplies its account's list, including the empty list for a local install.
export const AvailableProviders = createContext<readonly string[] | undefined>(
  undefined
);

export function useProvider(...slugs: IntegrationId[]) {
  const available = useContext(AvailableProviders);
  if (available === undefined) return true;
  if (slugs.length === 0) return available.length > 0;
  return slugs.some((slug) => available.includes(slug));
}
