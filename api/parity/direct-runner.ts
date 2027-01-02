// Only the external Hevy and mail responses are simulated. The standalone
// listener executes the requests. No HTTP, SDK, Redis or application imports.
import assert from "node:assert/strict";
import { SQL } from "bun";

const password = process.env.FIXTURE_PARITY_DB_PASSWORD;
const port = Number(process.env.PARITY_DB_PORT);
assert.ok(port);
assert.ok(password && /^[a-f0-9]{48}$/.test(password));
const sql = new SQL(
  `postgresql://kamille_parity_fixture:${password}@127.0.0.1:${port}/kamille_api_test`
);
const key = await crypto.subtle.importKey(
  "raw",
  new Uint8Array(32).fill(1),
  "AES-GCM",
  false,
  ["decrypt"]
);

let mail = 0;
let links = 0;
const deadline = Date.now() + 600_000;
while (Date.now() < deadline) {
  const [{ delivery, grant, now }] = await sql`
    SELECT public.kamille_worker_summary_request(NULL,NULL) AS delivery,
           public.kamille_worker_hevy_claim_link() AS grant,
           extract(epoch FROM clock_timestamp())::float8*1000 AS now`;
  if (delivery) {
    assert.equal(++mail, 1);
    assert.equal(delivery.user, "auth-parity");
    assert.equal(delivery.period, "weekly");
    const [{ accepted }] =
      await sql`SELECT public.kamille_worker_summary_request(
      ${delivery.ticket}::uuid,'{"result":"verify"}') AS accepted`;
    assert.equal(accepted, true);
  }
  if (grant) {
    // direct/connections_answers.rs sends keys that say what Hevy answers.
    const named = grant.user.startsWith("connections-");
    assert.ok(named || ++links === 1);
    assert.ok(named || grant.user === "auth-parity");
    assert.equal(grant.operation, "link");
    const message = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv: Buffer.from(grant.nonce, "base64") },
      key,
      Buffer.from(grant.cipher, "base64")
    );
    const { asked, ...packet } = JSON.parse(new TextDecoder().decode(message));
    // When the person began to wait. scripts/at-time.sh moves the clock of the API and of the
    // database, but not the one of this program.
    assert.ok(Math.abs(now - asked) < 60_000);
    const code = named ? packet.data.code : "synthetic-key";
    assert.deepEqual(packet, {
      id: grant.id,
      user: grant.user,
      operation: "link",
      provider: "hevy",
      data: { code },
    });
    const result = named ? code.replace("synthetic-", "") : "ok";
    // Require the claim to have erased both secrets. No real Hevy account
    // is installed by the synthetic response.
    const acknowledged = await sql`UPDATE public.kamille_api_provider_jobs
      SET outcome=jsonb_build_object('result',${result}::text) WHERE id=${grant.id}::uuid AND claimed
      AND cipher IS NULL AND nonce IS NULL AND outcome IS NULL RETURNING id`;
    assert.equal(acknowledged.length, 1);
  }
  if (await Bun.file(process.argv[2]!).exists()) break;
  await Bun.sleep(100);
}
assert.equal(mail, 1);
assert.equal(links, 1);
await sql.close();
