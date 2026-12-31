/**
 * Builds the app, starts it on this machine against a new, empty database,
 * and tries it in a real browser. From web/, see `../docs/smoke.md`.
 *
 *   bun run smoke [--headed] [--random-port] [--no-build] [--app <folder>] [--serve] [-t <name>] [--workers <n>]
 *
 * Nothing here can reach production: every setting the app gets is written
 * out below, none is taken from the shell, a `.env` file or a secret manager, and the
 * app and the browser can only talk to this machine. macOS enforces that, so
 * it runs on a Mac only, and never in CI.
 */
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import {
  appendFileSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { tmpdir } from "node:os";
import { basename, join, resolve } from "node:path";
import { parseArgs } from "node:util";
import { CreateBucketCommand, S3Client } from "@aws-sdk/client-s3";
import { chromium } from "playwright-core";

const WEB = resolve(import.meta.dir, "..");
const { values: options } = parseArgs({
  args: process.argv.slice(2),
  options: {
    "random-port": { type: "boolean", default: false },
    headed: { type: "boolean", default: false },
    "no-build": { type: "boolean", default: false },
    app: { type: "string", default: WEB },
    serve: { type: "boolean", default: false },
    test: { type: "string", short: "t" },
    // Native auth permits two concurrent password checks.
    workers: { type: "string", default: "2" },
  },
});
// --app accepts a checkout or its web/ directory. Always pair it with
// that checkout's API, while running the tests from this web/ directory.
const target = resolve(options.app);
const APP = existsSync(join(target, "web/package.json"))
  ? join(target, "web")
  : target;
const ROOT = resolve(APP, "..");
const API = join(ROOT, "api");
const checkout = basename(ROOT);
/** Screenshots of failures and the servers' logs. Not in git. */
const OUTPUT = join(
  WEB,
  "coverage",
  "smoke",
  options["random-port"] ? `${checkout}-${process.pid}` : checkout
);

function stop(message: string): never {
  console.error(message);
  process.exit(1);
}

if (process.env.CI || process.env.GITHUB_ACTIONS) {
  stop("The smoke suite runs on your own machine only, not in CI.");
}
if (process.platform !== "darwin") {
  stop(
    "The smoke suite runs on macOS only: nothing else here keeps the app from\n" +
      "reaching other machines."
  );
}

if (
  !existsSync(join(APP, "package.json")) ||
  !existsSync(join(API, "Cargo.toml"))
) {
  stop("Expected a checkout with web/package.json and api/Cargo.toml.");
}

// Keep build and test settings independent of local deployment files.
const settingsRoots = new Set([WEB, resolve(WEB, ".."), APP, ROOT, API]);
const settings = [
  "",
  ".local",
  ".production",
  ".production.local",
  ".test",
  ".test.local",
]
  .flatMap((ending) =>
    [...settingsRoots].map((root) => join(root, `.env${ending}`))
  )
  .filter((file) => existsSync(file));
if (settings.length > 0) {
  stop(
    "The build would take settings from these. Move them away first:\n  " +
      settings.join("\n  ")
  );
}

// -- What has to be installed -----------------------------------------------

const postgresBin = [
  process.env.PG_BIN,
  "/opt/homebrew/opt/postgresql@16/bin",
  "/usr/local/opt/postgresql@16/bin",
].find((folder) => folder && existsSync(join(folder, "initdb")));
if (!postgresBin) {
  stop("PostgreSQL 16 was not found. Set PG_BIN to the folder with initdb.");
}
const redisBin = Bun.which("redis-server");
if (!redisBin) {
  stop("redis-server was not found: brew install redis");
}
if (!existsSync(chromium.executablePath())) {
  stop(
    "The browser is not downloaded yet (about 600 MB, in the user's cache):\n" +
      "  bunx playwright-core install chromium"
  );
}

/** Only the flow that uploads a picture needs it, and is left out without. */
const minioBin = Bun.which("minio");

// -- Processes, all of which end with this one ------------------------------

const scratch = mkdtempSync(join(tmpdir(), "kamille-smoke-"));
const postgresData = join(scratch, "postgres");
/** Each leads a process group of its own, so that what it started ends too. */
const running: ChildProcess[] = [];
let cleaned = false;

function endGroup({ pid }: ChildProcess) {
  try {
    process.kill(-pid!, "SIGKILL");
  } catch {
    // It has ended already, with all it started.
  }
}

function cleanUp() {
  if (cleaned) {
    return;
  }
  cleaned = true;
  // Newest first: the app before what it is connected to.
  for (const child of running.reverse()) {
    endGroup(child);
  }
  if (existsSync(join(postgresData, "postmaster.pid"))) {
    spawnSync(join(postgresBin!, "pg_ctl"), [
      ...["-D", postgresData, "-m", "immediate", "-w", "stop"],
    ]);
  }
  rmSync(scratch, { recursive: true, force: true });
}
process.on("exit", cleanUp);
for (const signal of ["SIGINT", "SIGTERM", "SIGHUP"] as const) {
  process.on(signal, () => process.exit(1));
}

/** Only what programs need to start. No secrets, whatever the shell has. */
const plainEnv: Record<string, string> = Object.fromEntries(
  ["PATH", "HOME", "TMPDIR", "LANG", "USER"].flatMap((name) =>
    process.env[name] ? [[name, process.env[name]!]] : []
  )
);

type Command = { cwd?: string; env?: Record<string, string>; input?: string };

/**
 * macOS itself stops what runs in here from reaching anything but this
 * machine, name lookups included.
 */
const BOX = [
  "(version 1)(allow default)",
  '(deny network-outbound (remote ip "*:*"))',
  '(deny network-outbound (literal "/private/var/run/mDNSResponder"))',
  '(allow network-outbound (remote ip "localhost:*"))',
].join("");
const inBox = (command: string[]) => [
  ...["/usr/bin/sandbox-exec", "-p", BOX],
  ...command,
];

/** Runs to the end. Shows what it printed only when it fails. */
function run(command: string[], { cwd = APP, env, input }: Command = {}) {
  const [file, ...args] = inBox(command);
  const done = spawnSync(file!, args, {
    cwd,
    env: { ...plainEnv, ...env },
    encoding: "utf8",
    input,
    maxBuffer: 64 * 1024 * 1024,
  });
  if (done.status !== 0) {
    stop(`${command.join(" ")} failed:\n${done.stdout}\n${done.stderr}`);
  }
  return done.stdout;
}

function start(
  name: string,
  command: string[],
  { cwd = APP, env }: Command = {}
) {
  const [file, ...args] = inBox(command);
  const log = openSync(join(OUTPUT, `${name}.log`), "w");
  const child = spawn(file!, args, {
    cwd,
    env: { ...plainEnv, ...env },
    stdio: ["ignore", log, log],
    detached: true,
  });
  running.push(child);
  child.on("exit", (code) => {
    if (!cleaned) {
      appendFileSync(join(OUTPUT, `${name}.log`), `\n[exit ${code}]\n`);
      stop(`${name} ended by itself:\n${tail(name)}`);
    }
  });
}

const tail = (name: string) =>
  readFileSync(join(OUTPUT, `${name}.log`), "utf8")
    .split("\n")
    .slice(-30)
    .join("\n");

const reserved = new Set([58081, 55432, 58085, 8091]);
const freePort = (): Promise<number> =>
  new Promise<number>((done, failed) => {
    const server = createServer().once("error", failed);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => {
        if (reserved.has(port)) {
          freePort().then(done, failed);
        } else {
          reserved.add(port);
          done(port);
        }
      });
    });
  });

async function until(what: string, ready: () => Promise<boolean>) {
  const giveUp = Date.now() + 60_000;
  while (!(await ready().catch(() => false))) {
    if (Date.now() > giveUp) {
      stop(`${what} did not start in a minute. Logs: ${OUTPUT}`);
    }
    await Bun.sleep(100);
  }
}

async function step<T>(name: string, work: () => T | Promise<T>): Promise<T> {
  const began = performance.now();
  process.stdout.write(`${name} … `);
  const result = await work();
  console.log(`${((performance.now() - began) / 1000).toFixed(1)} s`);
  return result;
}

/** Tries it out, at an address that is reserved for examples (RFC 5737). */
function checkBox() {
  const [file, ...args] = inBox([
    ...[process.execPath, "--no-env-file", "-e"],
    `require("node:net").connect(443, "192.0.2.1")
      .on("error", (error) => console.log(error.code));
     setTimeout(() => process.exit(), 1500);`,
  ]);
  const { stdout } = spawnSync(file!, args, {
    env: plainEnv,
    encoding: "utf8",
  });
  if (stdout.trim() !== "EPERM") {
    stop(
      `The app could reach other machines (${stdout.trim() || "no error"}).`
    );
  }
}

// -- The run ----------------------------------------------------------------

rmSync(OUTPUT, { recursive: true, force: true });
mkdirSync(OUTPUT, { recursive: true });
console.log(`Smoke logs: ${OUTPUT}`);

checkBox();
// Cargo puts every feature combination at the same debug path. Keep the
// rehearsal executables for --no-build even if another build runs later.
const binaries = join(API, "target/smoke");
const server = join(binaries, "kamille-api");
const migrate = join(binaries, "kamille-migrate");
const bun = [process.execPath, "--no-env-file"];
if (options["no-build"]) {
  for (const file of [
    server,
    migrate,
    join(APP, "dist/spa/client/index.html"),
  ]) {
    if (!existsSync(file))
      stop(`Missing build: ${file}. Run without --no-build.`);
  }
} else {
  await step("Building the SPA and native API", () => {
    run([...bun, "scripts/spa/build.ts"]);
    run(
      [
        "cargo",
        "build",
        "--offline",
        "--locked",
        "--manifest-path",
        "api/Cargo.toml",
        "-p",
        "kamille-api",
        "--features",
        "queue-rehearsal",
        "--bin",
        "kamille-api",
        "--bin",
        "kamille-migrate",
      ],
      { cwd: ROOT }
    );
    mkdirSync(binaries, { recursive: true });
    for (const binary of [server, migrate]) {
      const temporary = join(scratch, basename(binary));
      copyFileSync(join(API, "target/debug", basename(binary)), temporary);
      renameSync(temporary, binary);
    }
  });
}
// Other local builds can replace dist while the suite is running. Pin and
// serve a single private snapshot for the entire run.
cpSync(join(APP, "dist/spa/client"), join(scratch, "dist/spa/client"), {
  recursive: true,
});
const pins = join(scratch, "pins.json");
writeFileSync(
  pins,
  run(
    [...bun, join(APP, "scripts/spa/edge/pins.ts"), "https://website.invalid"],
    { cwd: scratch }
  )
);

const databasePort = await freePort();
const password = () => crypto.randomUUID().replaceAll("-", "");
const secrets = {
  owner: password(),
  reader: password(),
  writer: password(),
  auth: password(),
  jobs: password(),
  push: password(),
};
const db = (role: keyof typeof secrets) =>
  `postgresql://smoke_${role}:${secrets[role]}@127.0.0.1:${databasePort}/postgres`;

await step("Migrating a fresh database and granting roles", () => {
  const passwordFile = join(scratch, "password");
  writeFileSync(passwordFile, secrets.owner + "\n", { mode: 0o600 });
  run(
    [
      join(postgresBin, "initdb"),
      "-D",
      postgresData,
      "-U",
      "smoke_owner",
      "-A",
      "scram-sha-256",
      "--pwfile",
      passwordFile,
      "-E",
      "UTF8",
      "--no-locale",
    ],
    { cwd: scratch }
  );
  run(
    [
      join(postgresBin, "pg_ctl"),
      "-D",
      postgresData,
      "-w",
      "-l",
      join(OUTPUT, "postgres.log"),
      "-o",
      `-p ${databasePort} -h 127.0.0.1 -c unix_socket_directories='' -c fsync=off`,
      "start",
    ],
    { cwd: scratch }
  );
  run([migrate], {
    cwd: ROOT,
    env: { KAMILLE_MIGRATION_DATABASE_URL: db("owner") },
  });
  const psql = (input: string) =>
    run(
      [
        join(postgresBin, "psql"),
        "-X",
        "-w",
        "-v",
        "ON_ERROR_STOP=1",
        "-h",
        "127.0.0.1",
        "-p",
        String(databasePort),
        "-U",
        "smoke_owner",
        "-d",
        "postgres",
      ],
      { cwd: ROOT, input, env: { PGPASSWORD: secrets.owner } }
    );
  for (const file of ["api/grants.ts", "api/writer-grants.ts"]) {
    psql(run([...bun, file], { cwd: ROOT }));
  }
  psql(String.raw`
    \i api/grants/auth.sql
    CREATE ROLE smoke_reader LOGIN PASSWORD '${secrets.reader}' IN ROLE kamille_api_reader;
    ALTER ROLE smoke_reader SET default_transaction_read_only = on;
    CREATE ROLE smoke_writer LOGIN PASSWORD '${secrets.writer}' IN ROLE kamille_api_writer;
    CREATE ROLE smoke_auth LOGIN PASSWORD '${secrets.auth}' IN ROLE kamille_auth_service;
    CREATE ROLE smoke_jobs LOGIN PASSWORD '${secrets.jobs}';
    CREATE ROLE smoke_push LOGIN PASSWORD '${secrets.push}';
    \set push_role smoke_push
    \set jobs_role smoke_jobs
    \i api/grants/jobs.sql
  `);
});

const redisPort = await freePort();
const redisPassword = password();
const apiPort = await freePort();
const port = options["random-port"] ? await freePort() : 58081;
const origin = `http://127.0.0.1:${port}`;
const storagePort = await freePort();
const storage = {
  // Nothing listens there without MinIO.
  S3_ENDPOINT: `http://127.0.0.1:${storagePort}`,
  S3_REGION: "us-east-1",
  S3_BUCKET: "smoke",
  S3_ACCESS_KEY_ID: "smoke-only",
  S3_SECRET_ACCESS_KEY: "smoke-only-secret",
};
await step("Starting Rust, its workers and the local SPA edge", async () => {
  if (minioBin) {
    start(
      "minio",
      [
        ...[minioBin, "server", join(scratch, "minio")],
        ...["--address", `127.0.0.1:${storagePort}`],
      ],
      {
        cwd: scratch,
        env: {
          MINIO_ROOT_USER: storage.S3_ACCESS_KEY_ID,
          MINIO_ROOT_PASSWORD: storage.S3_SECRET_ACCESS_KEY,
          MINIO_BROWSER: "off",
          MINIO_UPDATE: "off",
        },
      }
    );
    const s3 = new S3Client({
      endpoint: storage.S3_ENDPOINT,
      region: storage.S3_REGION,
      forcePathStyle: true,
      credentials: {
        accessKeyId: storage.S3_ACCESS_KEY_ID,
        secretAccessKey: storage.S3_SECRET_ACCESS_KEY,
      },
    });
    await until("MinIO", async () => {
      await s3.send(new CreateBucketCommand({ Bucket: storage.S3_BUCKET }));
      return true;
    });
  }
  start(
    "redis",
    [
      redisBin,
      "--requirepass",
      redisPassword,
      ...["--port", String(redisPort), "--bind", "127.0.0.1"],
      ...["--save", "", "--appendonly", "no", "--dir", scratch],
    ],
    { cwd: scratch }
  );
  await until("Redis", async () =>
    tail("redis").includes("Ready to accept connections")
  );
  start("server", [server], {
    cwd: ROOT,
    env: {
      PORT: String(apiPort),
      KAMILLE_API_BIND: "127.0.0.1",
      KAMILLE_LOCAL_HTTP: "1",
      DATABASE_URL: db("reader"),
      KAMILLE_API_WRITE_DATABASE_URL: db("writer"),
      KAMILLE_AUTH_DATABASE_URL: db("auth"),
      KAMILLE_JOBS_DATABASE_URL: db("jobs"),
      KAMILLE_PUSH_DATABASE_URL: db("push"),
      KAMILLE_STANDALONE: "1",
      KAMILLE_RUST_JOBS: "1",
      KAMILLE_RUST_PICTURES: "1",
      KAMILLE_RUST_PUSH: "0",
      KAMILLE_RUST_BOOK_IMPORTS: "1",
      KAMILLE_RUST_LETTERBOXD: "1",
      KAMILLE_RUST_TODOIST: "1",
      KAMILLE_RUST_HARDCOVER: "1",
      KAMILLE_RUST_HEVY_EXPORT: "1",
      KAMILLE_RUST_GITHUB_SYNC: "1",
      REDIS_URL: `redis://:${redisPassword}@127.0.0.1:${redisPort}`,
      BETTER_AUTH_SECRET: password() + password(),
      INTEGRATIONS_KMS_KEY: Buffer.alloc(32, 7).toString("base64"),
      // Exercise configured navigation without storing grants or leaving loopback.
      SPOTIFY_CLIENT_ID: "offline-fixture",
      SPOTIFY_CLIENT_SECRET: password(),
      TODOIST_CLIENT_ID: "offline-fixture",
      TODOIST_CLIENT_SECRET: password(),
      EMAIL_DELIVERY: "off",
      ...storage,
    },
  });
  const ready = async (address: string) =>
    (await fetch(address + "/readyz", { redirect: "error", proxy: "" })).ok;
  await until("Rust", () => ready(`http://127.0.0.1:${apiPort}`));
  start("edge", [
    ...bun,
    join(APP, "scripts/spa/serve.ts"),
    pins,
    String(port),
    String(apiPort),
  ]);
  await until(
    "The local edge",
    async () => tail("edge").includes("Listening") && (await ready(origin))
  );
});

if (options.serve) {
  console.log(`Storage: ${minioBin ? JSON.stringify(storage) : ""}`);
  console.log(
    `\n${origin}\n${db("owner")}\nCtrl+C stops and removes everything.`
  );
  await new Promise(() => {});
}

const [testBin, ...testArgs] = inBox([
  join(WEB, "node_modules/.bin/vitest"),
  "run",
  "--config",
  join(WEB, "smoke/vitest.config.ts"),
  `--maxWorkers=${options.workers}`,
  ...(options.test ? ["-t", options.test] : []),
]);
const tests = spawn(testBin!, testArgs, {
  cwd: WEB,
  env: {
    ...plainEnv,
    SMOKE_ORIGIN: origin,
    SMOKE_DATABASE_URL: db("owner"),
    SMOKE_OUTPUT: OUTPUT,
    SMOKE_APP: APP,
    SMOKE_STORAGE: minioBin ? JSON.stringify(storage) : "",
    SMOKE_HEADED: options.headed ? "1" : "",
  },
  stdio: "inherit",
  detached: true,
});
running.push(tests);
const code = await new Promise<number>((done) =>
  tests.on("exit", (status) => done(status ?? 1))
);
process.exit(code);
