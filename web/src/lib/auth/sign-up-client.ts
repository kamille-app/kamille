/**
 * Browser calls for the code steps: sign-up (`sign-up-code-plugin.ts`) and
 * email change (`change-email-code-plugin.ts`). Cookies they set are
 * HttpOnly, so the browser only carries them.
 */
export type SignUpStepPath = "send" | "verify" | "finish";
export type ChangeEmailStepPath = "send" | "confirm";

export class SignUpRequestError extends Error {
  readonly code: string;
  readonly status: number;
  readonly retryAfter?: number;
  readonly triesLeft?: number;
  /** Which fields were wrong, when the server says so. */
  readonly fields?: Record<string, boolean>;

  constructor(input: {
    message: string;
    code: string;
    status: number;
    retryAfter?: number;
    triesLeft?: number;
    fields?: Record<string, boolean>;
  }) {
    super(input.message);
    this.name = "SignUpRequestError";
    this.code = input.code;
    this.status = input.status;
    this.retryAfter = input.retryAfter;
    this.triesLeft = input.triesLeft;
    this.fields = input.fields;
  }
}

function fieldsOf(value: unknown): Record<string, boolean> | undefined {
  if (typeof value !== "object" || value === null) {
    return undefined;
  }
  return Object.fromEntries(
    Object.entries(value).filter(
      (entry): entry is [string, boolean] => typeof entry[1] === "boolean"
    )
  );
}

function numberOrUndefined(value: unknown): number | undefined {
  return typeof value === "number" && Number.isFinite(value)
    ? value
    : undefined;
}

export function signUpStep<T = Record<string, unknown>>(
  step: SignUpStepPath,
  body: Record<string, unknown>,
  fetchImpl: typeof fetch = fetch
): Promise<T> {
  return authCodeStep<T>(`/sign-up/code/${step}`, body, fetchImpl);
}

export function changeEmailStep<T = Record<string, unknown>>(
  step: ChangeEmailStepPath,
  body: Record<string, unknown>,
  fetchImpl: typeof fetch = fetch
): Promise<T> {
  return authCodeStep<T>(`/change-email/code/${step}`, body, fetchImpl);
}

async function authCodeStep<T>(
  path: string,
  body: Record<string, unknown>,
  fetchImpl: typeof fetch
): Promise<T> {
  let response: Response;
  try {
    response = await fetchImpl(`/api/auth${path}`, {
      method: "POST",
      credentials: "same-origin",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
  } catch {
    throw new SignUpRequestError({
      message: "Check your connection and try again.",
      code: "NETWORK",
      status: 0,
    });
  }
  const data = (await response.json().catch(() => null)) as Record<
    string,
    unknown
  > | null;
  if (!response.ok) {
    const headerWait =
      Number(
        response.headers.get("Retry-After") ??
          response.headers.get("X-Retry-After")
      ) || NaN;
    const retryAfter =
      numberOrUndefined(data?.retryAfter) ?? numberOrUndefined(headerWait);
    const ours = typeof data?.code === "string";
    let message =
      typeof data?.message === "string" && data.message
        ? data.message
        : "Something went wrong. Try again.";
    // better-auth's own brake on /sign-up paths answers without our code.
    if (response.status === 429 && !ours) {
      message = retryAfter
        ? `Too many tries. Wait ${retryAfter} seconds and try again.`
        : "Too many tries. Wait a minute and try again.";
    }
    throw new SignUpRequestError({
      message,
      code: ours ? (data?.code as string) : "UNKNOWN",
      status: response.status,
      retryAfter,
      triesLeft: numberOrUndefined(data?.triesLeft),
      fields: fieldsOf(data?.fields),
    });
  }
  return (data ?? {}) as T;
}
