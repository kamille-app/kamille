/** Generate SQL for the schema owner. Does not connect to any service. */
import reader from "./reader.json";

function identifier(name: string) {
  if (!/^[a-z_][a-z0-9_]*$/.test(name)) throw new Error("Invalid identifier");
  return '"' + name + '"';
}

// Group roles are cluster-wide. Do not reuse a privileged or login role.
const sql = [
  `BEGIN;
SET LOCAL lock_timeout = '5s';
DO $$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'kamille_api_reader') THEN
    CREATE ROLE kamille_api_reader NOLOGIN;
  ELSIF EXISTS (
    SELECT 1 FROM pg_roles WHERE rolname = 'kamille_api_reader'
    AND (rolcanlogin OR rolsuper OR rolcreaterole OR rolcreatedb OR rolbypassrls OR rolreplication)
  ) THEN
    RAISE EXCEPTION 'Expected an unprivileged reader group';
  END IF;
END $$;
GRANT USAGE ON SCHEMA public TO kamille_api_reader;`,
];
for (const [table, columns] of Object.entries(reader)) {
  const fields = columns.map(identifier).join(", ");
  sql.push(
    `GRANT SELECT (${fields}) ON public.${identifier(table)} TO kamille_api_reader;`
  );
}
sql.push("COMMIT;");
process.stdout.write(sql.join("\n") + "\n");
