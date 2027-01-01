// Run with bun --no-env-file web/scripts/queue-interop.ts. Never use a shared Redis.
import { strict as assert } from "node:assert";
import { spawn, execFileSync } from "node:child_process";
import { generateKeyPairSync, randomUUID } from "node:crypto";
import { once } from "node:events";
import { createServer } from "node:net";
import { setTimeout as sleep } from "node:timers/promises";
import reviewedAliases from "../../api/server/src/jobs/reviewed-aliases.json";
import originalAliases from "../src/lib/fitness/catalog/reviewed-aliases.json";
import registry from "../../api/server/src/jobs/registry.json";
import { Queue, Worker } from "bullmq";
import { Redis } from "ioredis";

// The scheduled jobs of the maintenance worker, as in `native` in schedules.rs.
const maintenance = registry
  .filter((job) => job.queue === "kamille" && job.schedule)
  .map((job) => job.name)
  .sort();

execFileSync(
  "cargo",
  ["build", "--locked", "-p", "kamille-api", "--example", "queue_probe"],
  {
    cwd: "api",
    stdio: "inherit",
  }
);
assert.deepEqual(reviewedAliases, originalAliases);
// What Cargo may know of the caller's environment. It includes everything that
// selects a profile, CI too, or Cargo builds the workspace once more.
const cargo = Object.fromEntries(
  [
    "PATH",
    "HOME",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "CI",
    "CARGO_TARGET_DIR",
    "CARGO_INCREMENTAL",
    "CARGO_PROFILE_DEV_DEBUG",
    "CARGO_PROFILE_TEST_DEBUG",
  ].map((name) => [name, process.env[name]])
);
const port = await freePort();
const password = randomUUID();
const redis = spawn(
  "redis-server",
  [
    "--bind",
    "127.0.0.1",
    "--port",
    String(port),
    "--requirepass",
    password,
    "--save",
    "",
    "--appendonly",
    "no",
  ],
  { stdio: "ignore" }
);
const connection = {
  host: "127.0.0.1",
  port,
  password,
  maxRetriesPerRequest: null,
};
const client = new Redis({ ...connection, maxRetriesPerRequest: 1 });
client.on("error", () => {});
try {
  await until(
    async () =>
      redis.exitCode === null &&
      (await client.ping().catch(() => null)) === "PONG"
  );
  // A downtime cutover adopts the old mixed queue in place. An existing
  // occurrence must keep its key, timestamp, options and attempt count.
  const solo = new Queue("kamille", { connection: { ...connection, db: 1 } });
  const split = new Queue("kamille-maintenance", {
    connection: { ...connection, db: 1 },
  });
  try {
    const takeover = () =>
      execFileSync("api/target/debug/examples/queue_probe", [], {
        stdio: "pipe",
        env: {
          PROBE_PORT: String(port),
          PROBE_PASSWORD: password,
          KAMILLE_STANDALONE: "1",
          KAMILLE_RUST_PUSH: "0",
        },
      });
    const test = registry.find((item) => item.name === "summary-emails");
    assert(test?.schedule);
    const s = test.schedule;
    await solo.upsertJobScheduler(
      s.id,
      { pattern: s.pattern, tz: "UTC" },
      {
        name: test.name,
        data: {},
        opts: {
          attempts: s.attempts,
          backoff: { type: "exponential", delay: 30000 },
          removeOnComplete: s.completed,
          removeOnFail: s.failed,
        },
      }
    );
    const before = await solo.getJobScheduler(s.id);
    const held = await split.add("github-sync", {}, { delay: 60000 });
    assert.throws(takeover, /unattended queue/);
    await held.remove();
    takeover();
    assert.deepEqual(await solo.getJobScheduler(s.id), before);
    assert.equal(await solo.getJobSchedulersCount(), maintenance.length);
    assert.equal(await split.getJobSchedulersCount(), 0);
    assert.equal(await solo.getGlobalConcurrency(), 1);
  } finally {
    await Promise.all([solo.close(), split.close()]);
  }
  if (process.env.PROBE_PG_PORT) {
    execFileSync(
      "scripts/fixture-test.sh",
      [
        "kamille-api",
        "github_round_trip",
        "--features",
        "queue-rehearsal",
        "--lib",
      ],
      {
        stdio: "inherit",
        env: {
          ...process.env,
          PROBE_PORT: String(port),
          PROBE_PASSWORD: password,
        },
      }
    );
    const continuation = new Queue("github-rehearsal", { connection });
    try {
      const jobs = await continuation.getDelayed();
      assert.equal(jobs.length, 1);
      assert.equal(jobs[0].name, "github-sync");
      assert.deepEqual(jobs[0].data, { userId: "gh" });
      assert.equal(jobs[0].opts.deduplication?.keepLastIfActive, true);
      assert((jobs[0].opts.delay ?? 0) > 30000);
    } finally {
      await continuation.close();
    }
    await jobsTest("every_job_has_a_consumer", "km_consumers", 2, {
      MEDIA_CATALOG_COVERS_DAILY: "1",
    });
    await jobsTest("books::books_jobs_answer", "km_books_jobs", 3, {
      MEDIA_CATALOG_COVERS_DAILY: "72",
      MEDIA_CATALOG_HARDCOVER_DAILY: "72",
      HARDCOVER_CATALOG_TOKEN: "catalogue",
    });
  }
  await test();
} finally {
  client.disconnect();
  redis.kill();
}
/**
 * A test of jobs.rs/consumers through the workers of a complete installation, with a
 * database and a part of Redis of its own. The outside services are local, and all other
 * requests go to a proxy that the test watches. The environment has nothing of the
 * caller's.
 */
async function jobsTest(
  test: string,
  name: string,
  redisDatabase: number,
  settings: Record<string, string>
) {
  const { PROBE_PG_PORT, PROBE_PG_PASSWORD, PROBE_PUSH_PASSWORD } = process.env;
  const { PGHOST, PGPORT, PROBE_OWNER_URL } = process.env;
  assert(PGHOST && /^\/tmp\/km-queue\.[a-zA-Z0-9]+$/.test(PGHOST));
  assert.equal(PGPORT, PROBE_PG_PORT);
  const proxy = `http://127.0.0.1:${await freePort()}`;
  const database = (role: string, secret?: string) =>
    `postgres://km_test_${role}:${secret}@127.0.0.1:${PGPORT}/${name}`;
  const services = ["HARDCOVER", "TODOIST", "WHOOP", "STRAVA", "SPOTIFY"];
  const clients = [...services, "GOOGLE_CALENDAR", "GITHUB_APP"].flatMap(
    (name) => [
      [`${name}_CLIENT_ID`, "fixture"],
      [`${name}_CLIENT_SECRET`, "fixture"],
    ]
  );
  const { privateKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
  const on = ["JOBS", "BOOK_IMPORTS", "LETTERBOXD", "TODOIST", "HARDCOVER"];
  const switches = [...on, "HEVY_EXPORT", "GITHUB_SYNC", "PICTURES", "PUSH"];
  execFileSync(
    "scripts/fixture-test.sh",
    [
      "kamille-api",
      test,
      "--features",
      "queue-rehearsal",
      "--lib",
    ],
    {
      stdio: "inherit",
      env: {
        ...cargo,
        PGHOST,
        PGPORT,
        PGUSER: "postgres",
        // Cargo has every package by now, so only the test asks for anything.
        CARGO_NET_OFFLINE: "true",
        HTTPS_PROXY: proxy,
        HTTP_PROXY: proxy,
        NO_PROXY: "127.0.0.1",
        KAMILLE_STANDALONE: "1",
        ...Object.fromEntries(switches.map((k) => [`KAMILLE_RUST_${k}`, "1"])),
        KAMILLE_JOBS_DATABASE_URL: database("worker", PROBE_PG_PASSWORD),
        KAMILLE_PUSH_DATABASE_URL: database("push", PROBE_PUSH_PASSWORD),
        JOBS_OWNER_URL: `${PROBE_OWNER_URL}/${name}`,
        REDIS_URL: `redis://:${password}@127.0.0.1:${port}/${redisDatabase}`,
        EMAIL_DELIVERY: "off",
        PROBLEM_ALERTS_EMAIL: "off",
        INTEGRATIONS_KMS_KEY: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        ...settings,
        GITHUB_APP_SLUG: "fixture",
        ...Object.fromEntries(clients),
        APNS_KEY: privateKey
          .export({ type: "pkcs8", format: "pem" })
          .toString(),
        APNS_KEY_ID: "key",
        APNS_TEAM_ID: "team",
        APNS_BUNDLE_ID: "app.test",
      },
    }
  );
}
async function freePort() {
  const server = createServer().listen(0, "127.0.0.1");
  await once(server, "listening");
  const address = server.address();
  assert(address && typeof address === "object");
  await new Promise<void>((resolve) => server.close(() => resolve()));
  return address.port;
}
async function until(
  ready: () => Promise<boolean>,
  missing = () => "the queue peer"
) {
  const deadline = Date.now() + 120_000;
  while (!(await ready())) {
    assert(Date.now() < deadline, `Timed out waiting for ${missing()}`);
    await sleep(50);
  }
}
/** What the workers still have to do for a row of maintenance.sql. */
function unfinished() {
  const { PATH, PGHOST, PGPORT, PROBE_PG_PORT } = process.env;
  assert(PGHOST && /^\/tmp\/km-queue\.[a-zA-Z0-9]+$/.test(PGHOST));
  assert.equal(PGPORT, PROBE_PG_PORT);
  return execFileSync(
    "psql",
    ["-XAtq", "-v", "ON_ERROR_STOP=1", "-f", "api/parity/maintenance-open.sql"],
    {
      encoding: "utf8",
      env: {
        PATH,
        PGHOST,
        PGPORT,
        PGDATABASE: "postgres",
        PGUSER: "postgres",
      },
    }
  ).trim();
}
async function test() {
  const bun = new Queue("kamille-test-bun", { connection });
  const rust = new Queue("kamille-test-rust", { connection });
  const worker = new Worker(
    rust.name,
    async (job) => ({ received: job.data }),
    { connection }
  );
  let peer: ReturnType<typeof spawn> | undefined;
  try {
    const alert = await bun.add(
      "push-alert",
      { device: 42 },
      {
        attempts: 3,
        backoff: { type: "asked", delay: 30000 },
        removeOnComplete: 100,
        removeOnFail: 200,
      }
    );
    const failed = await bun.add("failed", {}, { attempts: 3 });
    for (let i = 0; i < 2; i++)
      await bun.add(
        "push-badge",
        { device: 42 },
        { delay: 300, deduplication: { id: "device-42", ttl: 1000 } }
      );
    await bun.upsertJobScheduler(
      "test-poll",
      { pattern: "*/1 * * * * *", tz: "UTC" },
      { name: "test-poll", data: {} }
    );
    const existing = new Queue("kamille", { connection });
    try {
      // Seed one schedule that is still owned by the original queue.
      const legacy = registry.find(
        (job) =>
          job.queue === "kamille" &&
          job.schedule &&
          !maintenance.includes(job.name)
      );
      if (legacy?.schedule) {
        const s = legacy.schedule;
        await existing.upsertJobScheduler(
          s.id,
          { pattern: s.pattern, tz: "UTC" },
          {
            name: legacy.name,
            data: {},
            opts: {
              attempts: s.attempts,
              backoff: { type: "exponential", delay: 30000 },
              removeOnComplete: s.completed,
              removeOnFail: s.failed,
            },
          }
        );
      }
    } finally {
      await existing.close();
    }
    if (process.env.PROBE_PG_PORT && process.env.PROBE_PG_PASSWORD) {
      const pictures = new Queue("kamille-pictures", { connection });
      try {
        await pictures.add("food-pictures", {}, { jobId: "picture-probe" });
        const pgPort = Number(process.env.PROBE_PG_PORT);
        const pw = process.env.PROBE_PG_PASSWORD;
        assert(Number.isInteger(pgPort) && pgPort > 0 && pgPort <= 65535);
        assert(/^[0-9a-f-]{36}$/.test(pw));
        execFileSync(
          "scripts/fixture-test.sh",
          ["kamille-api", "consume_picture_fixture", "--bin", "kamille-api"],
          {
            stdio: "inherit",
            env: {
              ...cargo,
              KAMILLE_RUST_PICTURES: "1",
              REDIS_URL: `redis://:${password}@127.0.0.1:${port}/0`,
              KAMILLE_JOBS_DATABASE_URL: `postgres://km_test_worker:${pw}@127.0.0.1:${pgPort}/postgres`,
            },
          }
        );
        assert.equal(await pictures.getCompletedCount(), 1);
        assert.equal(await pictures.getGlobalConcurrency(), 1);
      } finally {
        await pictures.close();
      }
    }
    peer = spawn("api/target/debug/examples/queue_probe", [], {
      env: {
        PROBE_PG_PORT: process.env.PROBE_PG_PORT,
        PROBE_PG_PASSWORD: process.env.PROBE_PG_PASSWORD,
        PROBE_PUSH_PASSWORD: process.env.PROBE_PUSH_PASSWORD,
        PROBLEM_ALERTS_EMAIL: "off",
        KAMILLE_RUST_PUSH: "1",
        KAMILLE_RUST_LETTERBOXD: "1",
        KAMILLE_RUST_BOOK_IMPORTS: "1",
        EMAIL_DELIVERY: "off",
        MEDIA_CATALOG_COVERS_DAILY: "12",
        GITHUB_APP_SLUG: "probe",
        GITHUB_APP_CLIENT_ID: "test",
        GITHUB_APP_CLIENT_SECRET: "test",
        INTEGRATIONS_KMS_KEY: Buffer.alloc(32).toString("base64"),
        PROBE_PORT: String(port),
        PROBE_PASSWORD: password,
      },
      stdio: ["pipe", "inherit", "inherit"],
    });
    await until(async () => {
      assert.equal(peer?.exitCode, null, "Rust peer stopped");
      return (
        (await bun.getCompletedCount()) >= 4 &&
        (await rust.getCompletedCount()) >= 3 &&
        (await bun.getFailedCount()) === 1
      );
    });
    if (process.env.PROBE_PG_PORT) {
      const media = new Queue("kamille-media", { connection });
      try {
        const task = await media.add("media-catalog-warm", {});
        await until(async () => (await task.getState()) === "completed");
        const completed = await media.getJob(task.id!);
        assert.equal(completed?.returnvalue.hardcover, "disabled");
        assert.equal(completed?.returnvalue.tmdb, "disabled");
        assert.ok([1, "waiting"].includes(completed?.returnvalue.covers));
      } finally {
        await media.close();
      }
      const mixed = new Queue("kamille", { connection });
      try {
        const submissions = async () =>
          (await mixed.getJobs(["waiting", "delayed"])).filter(
            (j) =>
              !j.repeatJobKey &&
              [
                "todoist-push",
                "hevy-export",
                "github-sync",
                "hardcover-push",
              ].includes(j.name)
          );
        await until(async () => (await submissions()).length === 7);
        const jobs = await submissions();
        const exports = jobs.filter((j) => j.name === "hevy-export");
        assert.equal(exports.length, 2);
        const drain = exports.find((j) => !j.data.activityId);
        assert.deepEqual(drain?.data, { userId: "probe" });
        assert.equal(drain?.opts.attempts, 1);
        assert.equal(drain?.opts.removeOnFail, 200);
        assert.deepEqual(exports.find((j) => j.data.activityId)?.data, {
          userId: "probe",
          activityId: "00000000-0000-4000-8000-000000000090",
        });
        for (const name of ["github-sync", "hardcover-push"]) {
          const id = await mixed.getDeduplicationJobId(name + ":probe");
          const submitted = jobs.find((j) => j.id === id);
          assert(submitted);
          assert.equal(submitted.name, name);
          assert.deepEqual(submitted.data, { userId: "probe" });
          assert.equal(submitted.opts.attempts, 1);
          assert.equal(submitted.opts.deduplication?.replace, true);
          if (name === "github-sync") {
            assert.equal(submitted.opts.deduplication?.keepLastIfActive, true);
          } else {
            assert.equal(submitted.opts.delay, 15000);
            assert.equal(submitted.opts.deduplication?.ttl, 15000);
            assert.equal(submitted.opts.deduplication?.extend, true);
          }
        }
        for (const [prefix, trigger] of [
          ["todoist-open", "open"],
          ["todoist-push", null],
          ["todoist-webhook", "scheduled"],
        ] as const) {
          const dedup = prefix + ":probe";
          const id = await mixed.getDeduplicationJobId(dedup);
          const job = jobs.find((j) => j.id === id);
          assert(job);
          assert.deepEqual(
            job.data,
            trigger ? { userId: "probe", trigger } : { userId: "probe" }
          );
          assert.equal(job.opts.attempts, 1);
          assert.equal(job.opts.delay ?? 0, trigger === "open" ? 0 : 1500);
          if (trigger === "open")
            assert.equal(job.opts.deduplication?.ttl, 25000);
          else {
            assert.equal(job.opts.deduplication?.keepLastIfActive, true);
            assert.equal(job.opts.deduplication?.replace, true);
          }
        }
      } finally {
        await mixed.close();
      }
      const push = new Queue("kamille-push", { connection });
      try {
        const jobs = await push.getDelayed();
        assert.equal(jobs.length, 1);
        const deviceId = "00000000-0000-4000-8000-000000000098";
        const [badge] = jobs;
        assert.equal(badge.name, "push-badge");
        assert.deepEqual(badge.data, { deviceId });
        assert.equal(badge.opts.delay, 15000);
        assert.equal(badge.opts.attempts, 6);
        assert.equal((badge.opts.backoff as { type: string }).type, "asked");
        assert.equal(badge.opts.removeOnComplete, 100);
        assert.equal(badge.opts.removeOnFail, 200);
        assert.equal(
          await push.getDeduplicationJobId("push-badge:" + deviceId),
          badge.id
        );
      } finally {
        await push.close();
      }
    }
    for (const name of [
      "kamille",
      "kamille-maintenance",
      "kamille-pictures",
      "kamille-media",
    ]) {
      const q = new Queue(name, { connection });
      try {
        const expected = registry.filter(
          (e) =>
            e.schedule &&
            (maintenance.includes(e.name) ? "kamille-maintenance" : e.queue) ===
              name
        );
        assert.equal(await q.getJobSchedulersCount(), expected.length);
        for (const def of expected) {
          const s = def.schedule!;
          const job = await q.getJobScheduler(s.id);
          assert.equal(job?.name, def.name);
          assert.equal(job.pattern, s.pattern);
          assert.equal(job.tz, "UTC");
          assert.equal(job.template?.opts?.attempts ?? 1, s.attempts);
          assert.equal(job.template?.opts?.removeOnComplete, s.completed);
          assert.equal(job.template?.opts?.removeOnFail, s.failed);
          assert.deepEqual(job.template?.opts?.backoff, {
            type: "exponential",
            delay: 30000,
          });
        }
      } finally {
        await q.close();
      }
    }
    const done = await bun.getCompleted(0, 30);
    assert.equal(done.filter((j) => j.name === "push-badge").length, 1);
    const retry = await bun.getJob(alert.id!);
    assert.deepEqual(retry?.returnvalue, { data: { device: 42 }, attempt: 1 });
    assert.equal(retry?.attemptsMade, 2);
    assert(retry.finishedOn! >= retry.timestamp + 250);
    const error = await bun.getJob(failed.id!);
    assert.equal(error?.failedReason, "permanent");
    assert.equal(error?.attemptsMade, 1);
    const exported = await rust.getJob("export-1");
    assert.deepEqual(exported?.returnvalue, { received: { generation: 7 } });
    assert(exported.finishedOn! >= exported.timestamp + 250);
    for (const q of [bun, rust]) {
      assert(
        (await q.getCompleted()).filter((j) => j.name === "test-poll").length >=
          2
      );
      assert.equal(
        (await q.getJobScheduler("test-poll"))?.pattern,
        "*/1 * * * * *"
      );
      assert(await q.removeJobScheduler("test-poll"));
    }
    if (process.env.PROBE_PG_PORT) {
      const q = new Queue("kamille-maintenance", { connection });
      try {
        for (const [name, data] of [
          [
            "goodreads-match",
            {
              userId: "match-fixture",
              importId: "00000000-0000-4000-8000-000000000287",
            },
          ],
          [
            "goodreads-import",
            {
              userId: "import-fixture",
              importId: "00000000-0000-4000-8000-000000000288",
            },
          ],
          [
            "letterboxd-match",
            {
              userId: "match-fixture",
              importId: "00000000-0000-4000-8000-000000000201",
            },
          ],
          [
            "letterboxd-import",
            {
              userId: "import-fixture",
              importId: "00000000-0000-4000-8000-000000000202",
              generation: 1,
            },
          ],
        ] as const) {
          const film = await q.add(name, data, { attempts: 3 });
          await until(async () => (await film.getState()) === "completed");
          assert.deepEqual((await q.getJob(film.id!))?.returnvalue, {
            continued: true,
          });
          await until(async () =>
            (await q.getCompleted()).some(
              (j) => j.name === name && j.returnvalue?.finished
            )
          );
        }
        for (const name of [...maintenance, "unexpected"]) {
          if (name === "github-poll") {
            const mixed = new Queue("kamille", { connection });
            try {
              const previous =
                await mixed.getDeduplicationJobId("github-sync:probe");
              assert(previous);
              await (await mixed.getJob(previous))!.remove();
              await mixed.add(
                "github-sync",
                { userId: "probe" },
                {
                  delay: 300000,
                  jobId: "rate-limited-sync",
                  deduplication: {
                    id: "github-sync:probe",
                    keepLastIfActive: true,
                    replace: true,
                  },
                }
              );
            } finally {
              await mixed.close();
            }
          }
          const job = await q.add(name, {});
          await until(async () =>
            ["failed", "completed"].includes(await job.getState())
          );
          const stored = await q.getJob(job.id!);
          assert.equal(
            await job.getState(),
            name === "unexpected" ? "failed" : "completed",
            stored?.failedReason
          );
          if (name === "check-in-notify") {
            assert.deepEqual(stored?.returnvalue, {
              checked: 1,
              refreshed: 1,
              notified: 1,
              failed: 0,
            });
            const retry = await q.add(name, {});
            await until(async () => (await retry.getState()) === "completed");
            assert.deepEqual((await q.getJob(retry.id!))?.returnvalue, {
              checked: 1,
              refreshed: 0,
              notified: 0,
              failed: 0,
            });
            const push = new Queue("kamille-push", { connection });
            try {
              const checkInId = "00000000-0000-0000-0000-00000000006f";
              const week = "2026-01-04";
              for (const channel of ["push", "email"]) {
                const alert = await q.getJob(
                  `check-in-alert-${checkInId}-${week}-${channel}`
                );
                assert.equal(alert?.name, "check-in-alert");
                assert.deepEqual(alert?.data, {
                  userId: "probe",
                  week,
                  checkInId,
                  channel,
                });
                assert.equal(alert?.opts.attempts, 5);
                assert.equal(alert?.opts.delay, 10000);
                assert.deepEqual(alert?.opts.backoff, {
                  type: "exponential",
                  delay: 60000,
                });
                assert.equal(alert?.opts.removeOnComplete, 0);
                assert.equal(alert?.opts.removeOnFail, 200);
                assert(alert);
                await alert.promote();
                await until(async () => !(await q.getJob(alert.id!)));
                if (channel === "push") {
                  const deviceId = "00000000-0000-4000-8000-000000000098";
                  const submitted = await push.getJob(
                    `weekly-${checkInId}-${week}-${deviceId}`
                  );
                  assert.equal(submitted?.name, "push-alert");
                  assert.equal(submitted?.data.deviceId, deviceId);
                  assert.match(
                    submitted?.data.notificationId,
                    /^[0-9a-f-]{36}$/
                  );
                  assert.equal(submitted?.opts.attempts, 6);
                  assert.equal(
                    (submitted?.opts.backoff as { type: string }).type,
                    "asked"
                  );
                } else {
                  const interrupted = await q.add(
                    "check-in-alert",
                    { ...alert.data, sending: true },
                    { jobId: alert.id }
                  );
                  await until(
                    async () => (await interrupted.getState()) === "completed"
                  );
                  assert.deepEqual(
                    (await q.getJob(interrupted.id!))?.returnvalue,
                    {
                      outcome: "interrupted",
                    }
                  );
                  await interrupted.remove();
                  const foreign = await q.add(
                    "check-in-alert",
                    { ...alert.data, userId: "another" },
                    { jobId: alert.id }
                  );
                  await until(
                    async () => (await foreign.getState()) === "completed"
                  );
                  assert.deepEqual((await q.getJob(foreign.id!))?.returnvalue, {
                    outcome: "dropped",
                  });
                  await foreign.remove();
                }
              }
            } finally {
              await push.close();
            }
          }
          if (name === "storage-erasure") {
            assert.deepEqual(stored?.returnvalue, {
              moved: 1,
              notMoved: 2,
              erased: 2,
              failed: 3,
              remaining: 8,
            });
          }
          if (name === "github-poll") {
            assert.deepEqual(stored?.returnvalue, {
              checked: 2,
              queued: 2,
              busy: 0,
              cleaned: 0,
            });
            const mixed = new Queue("kamille", { connection });
            try {
              const syncs = (
                await mixed.getJobs(["waiting", "delayed"])
              ).filter((j) => j.name === "github-sync");
              assert.equal(syncs.length, 2);
              const retry = syncs.find((j) => j.id === "rate-limited-sync");
              assert.equal(await retry?.getState(), "delayed");
              assert.equal(retry?.opts.delay, 300000);
              const id =
                await mixed.getDeduplicationJobId("github-sync:hourly");
              const fresh = syncs.find((j) => j.id === id);
              assert.deepEqual(fresh?.data, { userId: "hourly" });
              assert.equal(fresh?.opts.removeOnFail, 200);
              assert.equal(fresh?.opts.attempts, 1);
            } finally {
              await mixed.close();
            }
          }
          if (name === "summary-emails") {
            assert.deepEqual(stored?.returnvalue, {
              checked: 0,
              sent: 0,
              skippedEmpty: 0,
            });
          }
          if (
            [
              "google-calendar-poll",
              "whoop-poll",
              "strava-poll",
              "hardcover-poll",
              "todoist-poll",
            ].includes(name)
          ) {
            assert.deepEqual(stored?.returnvalue, {
              checked: 0,
              synced: 0,
              busy: 0,
              failed: 0,
              deferred: 0,
            });
          }
          if (name === "spotify-poll") {
            assert.deepEqual(stored?.returnvalue, { checked: 0, failed: 0 });
          }
          if (name === "hevy-poll") {
            // The exercise-link fixture has no API key. Fail locally and report the run.
            assert.deepEqual(stored?.returnvalue, {
              checked: 1,
              synced: 0,
              busy: 0,
              failed: 1,
              deferred: 0,
            });
          }
          if (name === "tmdb-catalog-refresh") {
            assert.deepEqual(stored?.returnvalue, {
              refreshed: 0,
              blanked: 1,
              failed: 0,
              deleted: 0,
              pruned: 0,
            });
          }
          if (name === "notification-prune") {
            assert.deepEqual(stored?.returnvalue, {
              abandonedUploads: 1,
              commentEmails: 1,
              counters: 1,
              deleted: 0,
              mealPhotos: {
                deletedAccountFiles: 0,
                expiredUploads: 1,
                forgottenUploads: 0,
                leftoverFiles: 1,
                orphanPhotos: 0,
              },
              problems: 0,
              pushDevices: 0,
              routeTimings: 0,
            });
          }
          if (name === "idempotency-key-prune")
            assert.deepEqual(stored?.returnvalue, {
              deleted: 5001,
              taskSyncLog: 1,
            });
          if (name === "sync-run-prune")
            assert.deepEqual(stored?.returnvalue, {
              deleted: 1,
              oauthClients: 1,
            });
          if (name === "unexpected")
            assert.equal(stored?.failedReason, "unexpected maintenance job");
          console.log("Verified", name);
        }
        const gone = await q.add("hardcover-covers", { userId: "gone" });
        await until(async () => (await gone.getState()) === "completed");
        assert.deepEqual((await q.getJob(gone.id!))?.returnvalue, {
          skipped: "account_deleted",
        });
        const start = await q.add("hardcover-covers", { userId: "probe" });
        await until(async () => (await start.getState()) === "completed");
        assert.deepEqual((await q.getJob(start.id!))?.returnvalue, {
          copied: 3,
          failed: 1,
          remaining: 1,
        });
        for (let failures = 1; failures <= 4; failures++) {
          const retryJob = async () =>
            (await q.getDelayed()).find((j) => j.name === "hardcover-covers");
          await until(async () => Boolean(await retryJob()));
          const retry = await retryJob();
          assert(retry);
          assert.equal(retry.opts.delay, 60000);
          assert.equal(retry.opts.attempts, 3);
          assert.deepEqual(retry.data.deferred, [
            { bookId: "10000000-0000-4000-8000-000000000002", failures },
          ]);
          await retry.promote();
          await until(async () => (await retry.getState()) === "completed");
          assert.deepEqual((await q.getJob(retry.id!))?.returnvalue, {
            copied: 0,
            failed: 1,
            remaining: failures < 4 ? 1 : 0,
          });
        }
        assert(
          !(await q.getDelayed()).some((j) => j.name === "hardcover-covers")
        );
        console.log("Verified cover pagination and bounded retries");
        const catalog = async (
          day: number,
          complete: boolean,
          books: unknown[],
          saved: number,
          unchanged: number,
          failed = 0
        ) => {
          const job = await q.add("hardcover-catalog", {
            complete,
            fetchedAt: new Date(Date.UTC(2026, 0, day)).toISOString(),
            books,
          });
          await until(async () =>
            ["failed", "completed"].includes(await job.getState())
          );
          assert.deepEqual((await q.getJob(job.id!))?.returnvalue, {
            saved,
            unchanged,
            failed,
          });
        };
        const first = {
          id: 101,
          title: " Search ",
          pageCount: -2,
          releaseYear: 3020,
          coverUrl: "https://example.invalid/cover-101",
        };
        const full = {
          id: 101,
          title: "Book",
          authors: [" Alice ", null],
          pageCount: 200,
        };
        await catalog(2, false, [first, null, {}], 1, 0);
        await catalog(
          3,
          true,
          [{ id: 102, title: "Invalid", pageCount: -1 }, full],
          1,
          0,
          1
        );
        await catalog(4, true, [full], 0, 1);
        await catalog(
          1,
          true,
          [{ ...first, title: "Older", pageCount: 1, releaseYear: 2000 }],
          0,
          1
        );
        await catalog(
          4,
          false,
          [
            {
              id: 101,
              title: "Partial",
              authors: ["Bob"],
              pageCount: 2,
              subtitle: "A subtitle",
            },
          ],
          1,
          0
        );
        await catalog(5, false, [first], 0, 1);
        await catalog(4, true, [{ id: 1, title: "Updated" }], 1, 0);
        console.log(
          "Verified catalogue freshness, invalid rows, fill-only updates and preserved covers"
        );
      } finally {
        await q.close();
      }
    }
    if (process.env.PROBE_PG_PORT) {
      // Nothing above waits for what the workers pick up from the database.
      let open = "";
      await until(
        async () => (open = unfinished()) === "",
        () => `the workers: ${open.replaceAll("\n", ", ")}`
      );
    }
    peer.stdin?.end("\n");
    assert.equal((await once(peer, "exit"))[0], 0);
    console.log(
      "Passed Bun/Rust scheduling, retries, failures, result decoding, delays and deduplication."
    );
  } finally {
    if (peer?.exitCode === null) peer.kill();
    await worker.close();
    await Promise.all([bun.close(), rust.close()]);
  }
}
