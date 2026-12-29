import { formatDocumentTitle } from "@/lib/document-title";

/**
 * Meta tags for a legal page, for the route's `head`. The tab title comes
 * from `DocumentTitle` in `LegalPage`, so the document has one `<title>`.
 */
export function legalHead(title: string, description: string) {
  const fullTitle = formatDocumentTitle([title]);
  return {
    meta: [
      { name: "description", content: description },
      { property: "og:title", content: fullTitle },
      { property: "og:description", content: description },
      { name: "twitter:title", content: fullTitle },
      { name: "twitter:description", content: description },
    ],
  };
}
