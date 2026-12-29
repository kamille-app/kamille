/**
 * Fields from a caught error that are safe to put on a log line.
 *
 * Drizzle writes every value of a failed statement into the error's message,
 * and Postgres repeats a value it could not read. What stays is what tells one
 * failure from another: the error class, the SQLSTATE code, the table and the
 * constraint, the statement without its values, and the call frames.
 *
 * The logger does this to every error it is given (`./index`), so
 * `{ err: error }` is all a caller has to write. Use the functions here for
 * error text that goes elsewhere: a database column, Redis, an answer.
 */
export type LoggedError = {
  name: string;
  message: string;
  stack?: string;
  status?: number;
  code?: string;
  schema?: string;
  table?: string;
  column?: string;
  constraint?: string;
  cause?: LoggedError;
  /** What an AggregateError holds. */
  errors?: LoggedError[];
};

const MAX_DEPTH = 8;
const PLAIN_CODE = /^[A-Z0-9_]{1,40}$/;
const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_$.]*$/;
const FRAME = /^\s+at\s/;
/** A frame ends in its place: a line of a value that starts with "at" does not. */
const PLACED_FRAME =
  /^\s+at\s.*(?::\d+(?::\d+)?\)?|\((?:native|unknown|<anonymous>)\)|\bnative)$/;
const MAX_NESTED = 10;
/** SQLSTATE class 22: Postgres quotes the value it could not take. */
const DATA_EXCEPTION = /^22[0-9A-Z]{3}$/;
/** `reading_entries_user_book_unique`: long, but a name and not a token. */
const SNAKE_CASE_NAME = /^[a-z]+\d{0,3}(?:_[a-z]+\d{0,3})+$/;

export function redactErrorForLog(error: unknown): LoggedError {
  return walk(error, new WeakSet(), 0);
}

function walk(
  error: unknown,
  seen: WeakSet<object>,
  depth: number
): LoggedError {
  if (depth > MAX_DEPTH) {
    return { name: "Error", message: "[cause chain truncated]" };
  }
  if (typeof error === "string") {
    return { name: "Error", message: redactMessage(error) || "Unknown error" };
  }
  if (typeof error !== "object" || error === null) {
    return {
      name: "Error",
      message: redactMessage(String(error)) || "Unknown error",
    };
  }
  if (seen.has(error)) {
    return { name: "Error", message: "[circular]" };
  }
  seen.add(error);

  const record = error as Record<string, unknown>;
  const rawMessage =
    typeof record.message === "string" ? record.message : "Unknown error";
  const message =
    redactMessage(rawMessage, plainCode(record.code)) || "Unknown error";
  const logged: LoggedError = { name: errorName(record), message };
  if (typeof record.stack === "string" && record.stack.length > 0) {
    logged.stack = loggedStack(logged.name, rawMessage, message, record.stack);
  }
  const status = readStatus(record, message);
  if (status != null) {
    logged.status = status;
  }
  assignDiagnostics(logged, record);
  if (record.cause !== undefined && record.cause !== error) {
    logged.cause = walk(record.cause, seen, depth + 1);
  }
  if (Array.isArray(record.errors)) {
    logged.errors = record.errors
      .slice(0, MAX_NESTED)
      .map((nested) => walk(nested, seen, depth + 1));
  }
  return logged;
}

/** Also true for an error made in another realm, as in a test's jsdom. */
export function isError(value: unknown): value is Error {
  return (
    value instanceof Error ||
    Object.prototype.toString.call(value) === "[object Error]"
  );
}

/** Drizzle's DrizzleQueryError does not set its own `name`. */
function errorName(record: Record<string, unknown>): string {
  const name =
    typeof record.name === "string" && record.name.length > 0
      ? record.name
      : "Error";
  if (name !== "Error" || !isError(record)) {
    return name;
  }
  const className = record.constructor?.name;
  return className && IDENTIFIER.test(className) ? className : name;
}

/**
 * Text that may hold the message of a failed statement, without its values.
 * Any other text is returned as it is.
 */
export function redactStatementText(text: string): string {
  return text.includes("Failed query:") ? redactMessage(text) : text;
}

/** An error message without statement values, tokens and addresses. */
export function redactMessage(text: string, code?: string): string {
  // A message has no stack frames. Parameter text and HTTP bodies run to
  // the end, including blank lines and lines that look like "at ...".
  let stripped = text;
  const query = stripped.indexOf("Failed query:");
  if (query >= 0) {
    // Any white space: some callers put a message on one line first.
    const paramsAt = stripped.slice(query).search(/\sparams:/i);
    if (paramsAt >= 0) {
      stripped = stripped.slice(0, query + paramsAt);
    }
  } else {
    stripped = withoutRefusedValue(stripped, code);
  }
  stripped = stripped.replace(/(HTTP \d{3}\b:[^\n]*?)\s+-\s+[\s\S]*$/, "$1");
  return stripped
    .split("\n")
    .map((line) => redactLine(line))
    .join("\n")
    .trim();
}

/**
 * `invalid input syntax for type uuid: "…"`. The value is the user's, and may
 * hold quotes and line breaks itself, so it ends at the last quote.
 */
function withoutRefusedValue(text: string, code: string | undefined): string {
  if (code && DATA_EXCEPTION.test(code)) {
    return text.replace(/"[\s\S]*"/, '"[redacted]"');
  }
  return text
    .replace(
      /\b(invalid input (?:syntax|value) for [^:"]+: )"[\s\S]*"/,
      '$1"[redacted]"'
    )
    .replace(/\b(value out of range: )"[\s\S]*"/, '$1"[redacted]"')
    .replace(/\b(value )"[\s\S]*"( is out of range)/, '$1"[redacted]"$2');
}

/**
 * The logged stack is the redacted message plus the call frames. The raw
 * stack starts with the raw message, so redacting it in place would keep
 * parameter text that sits above the first frame.
 */
function loggedStack(
  name: string,
  rawMessage: string,
  message: string,
  rawStack: string
): string {
  const frames = stackFrames(rawMessage, rawStack);
  const head = `${name}: ${message}`;
  return frames ? `${head}\n${frames}` : head;
}

function stackFrames(rawMessage: string, rawStack: string): string {
  // After the message, everything that starts as a frame is one.
  const at = rawMessage.length > 0 ? rawStack.indexOf(rawMessage) : -1;
  if (at >= 0) {
    return rawStack
      .slice(at + rawMessage.length)
      .split(/\r?\n/)
      .filter((line) => FRAME.test(line))
      .join("\n");
  }
  // The message was changed later, so the old one is still above the frames.
  const lines = rawStack.split(/\r?\n/);
  let end = lines.length;
  while (end > 0 && lines[end - 1] === "") {
    end -= 1;
  }
  let start = end;
  while (start > 0 && PLACED_FRAME.test(lines[start - 1] ?? "")) {
    start -= 1;
  }
  return lines.slice(start, end).join("\n");
}

/**
 * What to keep of a job's error after the job: what went wrong first, then the
 * statement. Drizzle's own message only has the statement.
 */
export function errorReason(error: unknown): string {
  const logged = redactErrorForLog(error);
  const { cause } = logged;
  if (!cause || !logged.message.startsWith("Failed query:")) {
    return logged.message;
  }
  const where = [
    cause.code,
    cause.table && `table ${cause.table}`,
    cause.constraint && `constraint ${cause.constraint}`,
  ].filter(Boolean);
  const detail = where.length > 0 ? ` (${where.join(", ")})` : "";
  return `${cause.name}: ${cause.message}${detail}. ${logged.message}`;
}

/**
 * Takes the values out of an error that a library is about to store or print
 * by itself. It stays the same object: BullMQ goes by its class and name.
 */
export function redactErrorInPlace(error: unknown): Error {
  const reason = errorReason(error);
  if (!isError(error)) {
    return new Error(reason);
  }
  const { message, stack } = redactErrorForLog(error);
  try {
    error.message = reason;
    if (stack) {
      error.stack = stack.replace(message, () => reason);
    }
    return error;
  } catch {
    // Frozen. Its class is lost, which is better than its values kept.
    return new Error(reason);
  }
}

/** The same for printing: a copy, as the original may still be in use. */
export function printableError(error: unknown): Error {
  return asError(redactErrorForLog(error));
}

function asError(logged: LoggedError): Error {
  const { name, message, stack, cause, errors, ...fields } = logged;
  const copy = new Error(message);
  Object.defineProperty(copy, "name", { value: name, configurable: true });
  copy.stack = stack ?? `${name}: ${message}`;
  Object.assign(copy, fields);
  if (cause) {
    copy.cause = asError(cause);
  }
  if (errors) {
    Object.assign(copy, { errors: errors.map(asError) });
  }
  return copy;
}

function redactLine(line: string): string {
  const labeled = line
    .replace(
      /\b(authorization\s*[:=]\s*)(?:bearer\s+|basic\s+)?\S+/gi,
      "$1[redacted]"
    )
    .replace(/\b(bearer|basic)\s+\S+/gi, "$1 [redacted]")
    .replace(
      /\b(access[_-]?token|refresh[_-]?token|client[_-]?secret|id[_-]?token|api[_-]?key)\b(\s*[:=]\s*["']?)\S+/gi,
      "$1$2[redacted]"
    )
    .replace(/\b(?:rediss?|postgres(?:ql)?):\/\/\S+/gi, "[redacted url]")
    // Not a package name such as `@scope/name`, nor a path that holds one.
    .replace(/[^\s@/'"`(<>,;:=[\]]+@[^\s@/'"`)<>,;[\]]+/g, "[redacted email]");
  // Stack frames are file paths. The length rule is for opaque tokens in
  // the message, not for `at function (path:line:col)` lines.
  if (/^\s+at\s/.test(line)) {
    return labeled;
  }
  return labeled.replace(/\b[A-Za-z0-9+/=_-]{32,}\b/g, (word) =>
    SNAKE_CASE_NAME.test(word) ? word : "[redacted]"
  );
}

function readStatus(
  record: Record<string, unknown>,
  message: string
): number | undefined {
  for (const key of ["status", "statusCode"] as const) {
    const value = record[key];
    if (typeof value === "number" && value >= 100 && value <= 599) {
      return value;
    }
  }
  const match = /HTTP (\d{3})\b/.exec(message);
  return match ? Number(match[1]) : undefined;
}

function assignDiagnostics(
  logged: LoggedError,
  record: Record<string, unknown>
): void {
  // Postgres.js says `table_name` where other drivers say `table`.
  const code = plainCode(record.code);
  if (code) {
    logged.code = code;
  }
  const schema = identifier(record.schema ?? record.schema_name);
  if (schema) {
    logged.schema = schema;
  }
  const table = identifier(record.table ?? record.table_name);
  if (table) {
    logged.table = table;
  }
  const column = identifier(record.column ?? record.column_name);
  if (column) {
    logged.column = column;
  }
  const constraint = identifier(record.constraint ?? record.constraint_name);
  if (constraint) {
    logged.constraint = constraint;
  }
}

function plainCode(value: unknown): string | undefined {
  return typeof value === "string" && PLAIN_CODE.test(value)
    ? value
    : undefined;
}

function identifier(value: unknown): string | undefined {
  return typeof value === "string" &&
    value.length > 0 &&
    value.length <= 128 &&
    IDENTIFIER.test(value)
    ? value
    : undefined;
}
