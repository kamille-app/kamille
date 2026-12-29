/**
 * Integration category type used in the internal integration system.
 *
 * Note: Landing page uses simpler categories ("productivity" instead of "tasks",
 * and doesn't include "health" - health integrations appear under "fitness" on landing).
 *
 * Use `mapIntegrationToLanding()` from `category-mapper.ts` to convert to landing categories.
 */
export type IntegrationCategory =
  "tasks" | "media" | "fitness" | "health" | "reading";

export type AuthType = "oauth" | "api_key" | "none";

export type ProviderDefinition = {
  slug: string;
  displayName: string;
  category: IntegrationCategory;
  authType: AuthType;
  capabilities: {
    read: boolean;
    write: boolean;
    webhooks: boolean;
    polling: boolean;
    sync?: boolean;
    resources: string[];
  };
  defaultScopes?: string[];
  websiteUrl?: string;
  docsUrl?: string;
  enabled: boolean;
};
