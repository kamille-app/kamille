export type LoadResult =
  | { status: number; kind: "json"; body: unknown }
  | { status: number; kind: "text"; body: string };
