import { useLayoutEffect } from "react";
import { formatDocumentTitle } from "@/lib/document-title";

type DocumentTitleProps =
  | { title: string; parts?: undefined }
  | { parts: ReadonlyArray<string | null | undefined>; title?: undefined };

/**
 * One tab title for the page that is on screen. React hoists `<title>` into
 * the document head on the server and on client navigation. The layout
 * effect covers the same update before paint when the head manager also
 * renders a title tag.
 */
export function DocumentTitle(props: DocumentTitleProps) {
  const text = props.title ?? formatDocumentTitle(props.parts ?? []);
  useLayoutEffect(() => {
    document.title = text;
  }, [text]);
  return <title>{text}</title>;
}
