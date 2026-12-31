has_table_privilege(r.oid, c.oid, 'INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
OR has_any_column_privilege(r.oid, c.oid, 'INSERT,UPDATE,REFERENCES')
-- Only the original PUBLIC SELECT of these two extension views is ambient.
-- An application namesake, modified ACL or column grant remains forbidden.
OR ((has_table_privilege(r.oid, c.oid, 'SELECT') OR has_any_column_privilege(r.oid, c.oid, 'SELECT'))
    AND NOT EXISTS (
      SELECT FROM pg_catalog.pg_depend d
      JOIN pg_catalog.pg_extension x ON x.oid = d.refobjid
      JOIN pg_catalog.pg_init_privs i ON i.classoid = d.classid AND i.objoid = d.objid
        AND i.objsubid = 0 AND i.privtype = 'e' AND i.initprivs = c.relacl
      WHERE c.relkind = 'v' AND c.relnamespace = 'public'::regnamespace
        AND c.relname IN ('pg_stat_statements', 'pg_stat_statements_info')
        AND d.classid = 'pg_catalog.pg_class'::regclass AND d.objid = c.oid
        AND d.objsubid = 0 AND d.deptype = 'e' AND d.refobjsubid = 0
        AND d.refclassid = 'pg_catalog.pg_extension'::regclass
        AND x.extname = 'pg_stat_statements' AND x.extnamespace = c.relnamespace
        AND x.extowner = c.relowner
        AND EXISTS (
          SELECT FROM aclexplode(c.relacl) a WHERE a.grantee <> c.relowner
          HAVING count(*) = 1 AND bool_and(a.grantee = 0 AND a.grantor = c.relowner
            AND a.privilege_type = 'SELECT' AND NOT a.is_grantable)
        )
        AND NOT EXISTS (
          SELECT FROM pg_catalog.pg_attribute a
          WHERE a.attrelid = c.oid AND cardinality(a.attacl) > 0
        )
    ))
OR CASE WHEN current_setting('server_version_num')::int >= 170000
        THEN has_table_privilege(r.oid, c.oid, 'MAINTAIN') ELSE false END
