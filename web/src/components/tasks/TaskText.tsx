import type { ComponentProps, MouseEvent } from "react";
import Markdown, { type Components, type Options } from "react-markdown";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import { type Processor, unified } from "unified";
import { cn } from "@/lib/utils";

/**
 * Markdown constructs a task's name or description never gets, so that
 * plain text keeps every character: "1. Call mum" stays a line, not a list,
 * "# 5 bus" isn't a heading, "&amp;" stays as typed and raw HTML and images
 * show as the text they are. Only inline formatting is left: bold, italic,
 * strikethrough, inline code and links, as Todoist shows them.
 */
const DISABLED_CONSTRUCTS = [
  "blockQuote",
  "characterReference",
  "codeFenced",
  "codeIndented",
  "definition",
  "headingAtx",
  "htmlFlow",
  "htmlText",
  "labelStartImage",
  "list",
  "setextUnderline",
  "thematicBreak",
  // GFM
  "table",
  "tasklistCheck",
  "gfmFootnoteDefinition",
  "gfmFootnoteCall",
  "gfmPotentialFootnoteCall",
];

function remarkInlineOnly(this: Processor) {
  const data = this.data();
  data.micromarkExtensions ??= [];
  data.micromarkExtensions.push({ disable: { null: DISABLED_CONSTRUCTS } });
}

const remarkPlugins: NonNullable<Options["remarkPlugins"]> = [
  [remarkGfm, { singleTilde: false }],
  remarkInlineOnly,
];

/**
 * Characters that can start formatting. Text without any of them renders
 * as the plain string it is, which keeps long lists cheap.
 */
const MAYBE_MARKDOWN = /[*_~`[\]<\\@]|www\.|https?:\/\/|mailto:|xmpp:/i;

const SAFE_PROTOCOLS = new Set(["http:", "https:", "mailto:"]);

/** Keeps http, https and mailto links; anything else shows as text. */
export function safeTaskUrl(url: string): string | null {
  try {
    return SAFE_PROTOCOLS.has(new URL(url).protocol) ? url : null;
  } catch {
    return null;
  }
}

type MdNode = { type: string; value?: string; children?: MdNode[] };

const parser = unified()
  .use(remarkParse)
  .use(remarkGfm, { singleTilde: false });
parser.use(remarkInlineOnly);

function nodeText(node: MdNode): string {
  if (node.type === "text" || node.type === "inlineCode") {
    return node.value ?? "";
  }
  if (node.type === "break") {
    return " ";
  }
  return (node.children ?? []).map(nodeText).join("");
}

/**
 * A task's text without its formatting, on one line: for aria-labels,
 * toasts and announcements, where "**Books**" should read "Books".
 */
export function plainTaskText(text: string): string {
  if (!MAYBE_MARKDOWN.test(text)) {
    return text.replace(/\s+/g, " ").trim();
  }
  const tree = parser.parse(text) as MdNode;
  return (tree.children ?? [])
    .map(nodeText)
    .join(" ")
    .replace(/\s+/g, " ")
    .trim();
}

const formatting: Components = {
  strong: ({ children }) => (
    <strong className="font-semibold">{children}</strong>
  ),
  em: ({ children }) => <em className="italic">{children}</em>,
  del: ({ children }) => <del className="line-through">{children}</del>,
  code: ({ children }) => (
    <code className="rounded bg-muted px-1 py-px font-mono text-[0.92em]">
      {children}
    </code>
  ),
};

/** Inside a row that is itself a button: a link shows only its text. */
const inlineComponents: Components = {
  ...formatting,
  p: ({ children }) => <>{children}</>,
  a: ({ children }) => <span className="underline">{children}</span>,
};

function TaskLink({ href, children }: ComponentProps<"a">) {
  if (!href) {
    return <>{children}</>;
  }
  return (
    <a
      className="text-primary underline underline-offset-2"
      href={href}
      // A tap on a link opens it and doesn't switch the field to editing.
      onClick={(event: MouseEvent) => event.stopPropagation()}
      rel="noopener noreferrer"
      target="_blank"
    >
      {children}
    </a>
  );
}

const blockComponents: Components = {
  ...formatting,
  p: ({ children }) => (
    <p className="whitespace-pre-wrap break-words [&+p]:mt-3">{children}</p>
  ),
  a: TaskLink,
};

function urlTransform(url: string): string | null {
  return safeTaskUrl(url);
}

/**
 * A task's name or description with its inline Markdown formatted, the
 * way Todoist shows it. `inline` is for list rows and one-line spots: line
 * breaks fold into spaces and links are just their text. `block` keeps
 * line breaks and makes links open in a new tab. The stored text is never
 * changed.
 */
export function TaskText({
  text,
  variant = "inline",
  className,
}: {
  text: string;
  variant?: "inline" | "block";
  className?: string;
}) {
  if (!MAYBE_MARKDOWN.test(text)) {
    return variant === "block" ? (
      <div className={cn("whitespace-pre-wrap break-words", className)}>
        {text}
      </div>
    ) : (
      <span className={className}>{text}</span>
    );
  }
  const markdown = (
    <Markdown
      components={variant === "block" ? blockComponents : inlineComponents}
      disallowedElements={["img"]}
      remarkPlugins={remarkPlugins}
      skipHtml
      urlTransform={urlTransform}
    >
      {variant === "block" ? text : text.replace(/\s*\n\s*/g, " ")}
    </Markdown>
  );
  return variant === "block" ? (
    <div className={cn("break-words", className)}>{markdown}</div>
  ) : (
    <span className={className}>{markdown}</span>
  );
}
