//! What the phone sent, which is erased after the person disconnected it.
use super::*;

pub(super) const GROUP: Group = Group {
    name: "phone",
    stored: include_str!("phone.txt"),
    service: None,
    tables: &[
        "apple_health_connections",
        "apple_health_streams",
        "apple_health_samples",
    ],
    scenarios: SCENARIOS,
};

/// Only how many rows a connection has.
pub(super) fn counts(table: &str) -> String {
    format!(
        "SELECT jsonb_build_object('connection',connection_id,'rows',count(*))
         FROM public.{table} GROUP BY connection_id"
    )
}

/// Connections by their number: one that is still connected, one with little, one with
/// more rows than a step removes of each kind, and one whose time has not come.
const PHONES: &str = "INSERT INTO apple_health_connections(id,public_id,user_id,connected_at,erase_after) OVERRIDING SYSTEM VALUE
      SELECT n,gen_random_uuid(),CASE WHEN n=1 THEN 'me' END,current_date-9,CASE WHEN n=4 THEN (current_date+1)::timestamp AT TIME ZONE 'UTC' END FROM generate_series(1,4) n;
    INSERT INTO apple_health_streams(connection_id,key,kind,type,unit,source,sample_count,bytes)
      SELECT c,md5(c||'-'||n)::uuid,'quantity','Steps','count','{}',1,1 FROM generate_series(1,4) c, generate_series(1,250) n WHERE c=3 OR n=1;
    INSERT INTO apple_health_samples(connection_id,stream_id,uuid,start_at,value)
      SELECT s.connection_id,min(s.id),md5(s.connection_id||'-'||n)::uuid,current_date,1 FROM apple_health_streams s, generate_series(1,5001) n
      WHERE s.connection_id=3 OR n<=3 GROUP BY s.connection_id,n";
const KEPT: &str = "CREATE FUNCTION kept() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''kept''; END';
    CREATE TRIGGER kept BEFORE DELETE ON apple_health_streams FOR EACH ROW WHEN (OLD.connection_id=2) EXECUTE FUNCTION kept()";
const FREE: &str = "DROP FUNCTION kept() CASCADE; UPDATE apple_health_connections SET erase_after=current_date-1 WHERE id=2";
/// The time until the next try doubles each time, up to a day.
const FIVE_TIMES: &str =
    "UPDATE apple_health_connections SET erase_after=current_date-1,erase_failures=5 WHERE id=2";
const OFTEN: &str =
    "UPDATE apple_health_connections SET erase_after=current_date-1,erase_failures=30 WHERE id=2";

const SCENARIOS: &[Scenario] = &[Scenario {
    name: "phones that were disconnected, of which the database keeps one at first",
    setup: PHONES,
    jobs: &[
        (Job::ErasePhone, KEPT),
        (Job::ErasePhone, ""),
        (Job::ErasePhone, FIVE_TIMES),
        (Job::ErasePhone, OFTEN),
        (Job::ErasePhone, FREE),
    ],
    answer: |_| None,
}];
