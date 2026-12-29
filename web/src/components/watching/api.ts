export class WatchingRequestError extends Error {
  readonly status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = "WatchingRequestError";
    this.status = status;
  }
}

export async function watchingFetch<T>(
  url: string,
  init?: RequestInit
): Promise<T> {
  const response = await fetch(url, init);
  const text = await response.text();
  let body: { error?: string } = {};
  if (text) {
    try {
      body = JSON.parse(text) as { error?: string };
    } catch {
      body = { error: text };
    }
  }
  if (!response.ok) {
    throw new WatchingRequestError(
      body.error || "Request failed",
      response.status
    );
  }
  return body as T;
}

export function jsonInit(
  method: string,
  body: unknown,
  keepalive = false
): RequestInit {
  return {
    method,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
    keepalive,
  };
}
