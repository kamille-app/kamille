//! The WHOOP days in the database.
use crate::core::whoop::{Day, Recovery};
use chrono::{NaiveDate, NaiveDateTime};
use kamille_platform::{
    connections,
    database::{Error, record, scalar},
};
use serde_json::Value;
use sqlx::{FromRow, PgPool, Row, postgres::PgRow};
use std::collections::HashMap;

impl FromRow<'_, PgRow> for Day {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            local_date: row.try_get("local_date")?,
            start_time: row.try_get("start_time")?,
            end_time: row.try_get("end_time")?,
            strain_state: row.try_get("strain_state")?,
            strain: row.try_get("strain")?,
            kilojoule: row.try_get("kilojoule")?,
            avg_hr: row.try_get("avg_hr")?,
            max_hr: row.try_get("max_hr")?,
            step_count: row.try_get("step_count")?,
            sleep_state: row.try_get("sleep_state")?,
            sleep_start: row.try_get("sleep_start")?,
            sleep_end: row.try_get("sleep_end")?,
            performance: row.try_get("performance")?,
            consistency: row.try_get("consistency")?,
            efficiency: row.try_get("efficiency")?,
            respiratory_rate: row.try_get("respiratory_rate")?,
            in_bed_milli: row.try_get("in_bed_milli")?,
            awake_milli: row.try_get("awake_milli")?,
            light_milli: row.try_get("light_milli")?,
            slow_wave_milli: row.try_get("slow_wave_milli")?,
            rem_milli: row.try_get("rem_milli")?,
            disturbance_count: row.try_get("disturbance_count")?,
            recovery_state: row.try_get("recovery_state")?,
            recovery_score: row.try_get("recovery_score")?,
            resting_hr: row.try_get("resting_hr")?,
            hrv_rmssd: row.try_get("hrv_rmssd")?,
            naps: row.try_get("naps")?,
            workouts: row.try_get("workouts")?,
        })
    }
}

impl FromRow<'_, PgRow> for Recovery {
    fn from_row(row: &PgRow) -> sqlx::Result<Self> {
        Ok(Self {
            local_date: row.try_get("local_date")?,
            recovery_score: row.try_get("recovery_score")?,
            hrv_rmssd: row.try_get("hrv_rmssd")?,
            resting_hr: row.try_get("resting_hr")?,
            strain: row.try_get("strain")?,
            step_count: row.try_get("step_count")?,
            asleep_ms: row.try_get("asleep_ms")?,
        })
    }
}

/// The connection as the app shows it. Nothing if the service was taken away.
pub(crate) async fn connection(pool: &PgPool, user: &str) -> Result<Option<Value>, Error> {
    let whoop = connections::connections(pool, user, &["whoop"]).await?;
    Ok(whoop.first().map(|whoop| whoop.brief()))
}

/// The stored state of the connection and its last sync. The view leaves out a deleted one.
pub(crate) async fn account(
    pool: &PgPool,
    user: &str,
) -> Result<Option<(Option<String>, Option<NaiveDateTime>)>, Error> {
    let account = record(
        "SELECT status, last_synced_at
           FROM public.kamille_api_mobile_whoop WHERE user_id = $1",
    );
    Ok(account.bind(user).fetch_optional(pool).await?)
}

/// The last days, newest first: those since `since`, and before `before`. A day with several
/// cycles is the last one that has a value.
pub(crate) async fn days(
    pool: &PgPool,
    user: &str,
    since: Option<NaiveDate>,
    before: Option<NaiveDate>,
    limit: i64,
) -> Result<Vec<Day>, Error> {
    let days = record(
        "SELECT DISTINCT ON (local_date) local_date, start_time, end_time, strain_state,
                strain::float8, kilojoule::float8, avg_hr, max_hr, step_count, sleep_state,
                sleep_start, sleep_end, performance::float8, consistency::float8, efficiency::float8,
                respiratory_rate::float8, in_bed_milli, awake_milli, light_milli, slow_wave_milli,
                rem_milli, disturbance_count, recovery_state, recovery_score, resting_hr,
                hrv_rmssd::float8, naps, workouts
           FROM whoop_cycles WHERE user_id = $1
            AND ($2::date IS NULL OR local_date >= $2)
            AND ($3::date IS NULL OR local_date < $3)
          ORDER BY local_date DESC,
                coalesce(recovery_score,strain,hrv_rmssd,resting_hr,performance,step_count) IS NULL,
                start_time DESC, id LIMIT $4",
    );
    let days = days.bind(user).bind(since).bind(before).bind(limit);
    Ok(days.fetch_all(pool).await?)
}

/// Every cycle of these days, both included, also of one with several.
pub(crate) async fn recoveries(
    pool: &PgPool,
    user: &str,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Recovery>, Error> {
    let rows = record(
        "SELECT local_date, recovery_score, hrv_rmssd::float8, resting_hr, strain::float8, step_count,
                nullif(coalesce(light_milli, 0)::bigint + coalesce(slow_wave_milli, 0)
                     + coalesce(rem_milli, 0), 0) AS asleep_ms
           FROM whoop_cycles WHERE user_id = $1 AND local_date BETWEEN $2 AND $3
          ORDER BY local_date",
    );
    Ok(rows.bind(user).bind(from).bind(to).fetch_all(pool).await?)
}

/// The recovery and the strain of each of these days that has one of them. They are those of
/// its last cycle with one.
pub(crate) async fn badges(
    pool: &PgPool,
    user: &str,
    days: &[NaiveDate],
) -> Result<HashMap<NaiveDate, Value>, Error> {
    let badges = record::<(NaiveDate, Value)>(
        "SELECT DISTINCT ON (local_date) local_date,
                jsonb_build_object('recoveryScore',recovery_score,'strain',nullif(strain,'NaN'::numeric))
           FROM whoop_cycles
          WHERE user_id = $1 AND local_date = ANY($2)
            AND (recovery_score IS NOT NULL OR nullif(strain,'NaN'::numeric) IS NOT NULL)
          ORDER BY local_date, start_time DESC, id",
    );
    let badges = badges.bind(user).bind(days).fetch_all(pool).await?;
    Ok(badges.into_iter().collect())
}

/// The latest 30 cycles for the website, including several of one day. Only the count of the
/// naps and known fields of the workouts are in it. A field that is missing stays missing, and a
/// nested value counts as none, as in the app. What WHOOP sent stays in the database.
pub(crate) async fn cycles(pool: &PgPool, user: &str) -> Result<Vec<Value>, Error> {
    let cycles = record::<(Value, i64)>(
        r#"SELECT jsonb_build_object(
             'id', id, 'localDate', local_date,
             'startTime', to_char(start_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'endTime', to_char(end_time,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'timezoneOffset', timezone_offset,
             'strain', nullif(strain,'NaN'), 'strainState', strain_state,
             'kilojoule', nullif(kilojoule,'NaN'), 'avgHr', avg_hr, 'maxHr', max_hr,
             'stepCount', step_count, 'recoveryScore', recovery_score,
             'recoveryState', recovery_state, 'restingHr', resting_hr,
             'hrvRmssd', nullif(hrv_rmssd,'NaN'), 'spo2', nullif(spo2,'NaN'),
             'skinTempC', nullif(skin_temp_c,'NaN'),
             'sleepPerformance', nullif(performance,'NaN'),
             'sleepConsistency', nullif(consistency,'NaN'),
             'sleepEfficiency', nullif(efficiency,'NaN'), 'sleepState', sleep_state,
             'sleepStart', to_char(sleep_start,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'sleepEnd', to_char(sleep_end,'YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),
             'inBedMilli', in_bed_milli,
             'napCount', CASE WHEN jsonb_typeof(naps) = 'array' THEN jsonb_array_length(naps) ELSE 0 END,
             'workouts', coalesce((
               SELECT jsonb_agg((
                 SELECT jsonb_object_agg(key, CASE WHEN jsonb_typeof(item->key) IN ('array','object')
                                                   THEN 'null'::jsonb ELSE item->key END)
                   FROM unnest(ARRAY['id','sportName','strain','start','end']) AS key
                  WHERE item ? key
               ) ORDER BY ord)
                 FROM jsonb_array_elements(CASE WHEN jsonb_typeof(workouts) = 'array'
                                                THEN workouts ELSE '[]'::jsonb END)
                      WITH ORDINALITY AS w(item, ord)
                WHERE jsonb_typeof(item) = 'object'
             ), '[]'::jsonb)
           ), (
             SELECT count(*)
               FROM jsonb_array_elements(CASE WHEN jsonb_typeof(workouts) = 'array'
                                              THEN workouts ELSE '[]'::jsonb END) AS item
              WHERE EXISTS (
                SELECT FROM unnest(ARRAY['id','sportName','strain','start','end']) AS key
                 WHERE jsonb_typeof(item->key) IN ('array','object'))
           )
           FROM whoop_cycles WHERE user_id = $1 ORDER BY start_time DESC, id LIMIT 30"#,
    );
    let cycles = cycles.bind(user).fetch_all(pool).await?;
    let odd: i64 = cycles.iter().map(|(_, odd)| odd).sum();
    if odd > 0 {
        tracing::warn!(
            workouts = odd,
            "WHOOP workouts have values of an unknown form"
        );
    }
    Ok(cycles.into_iter().map(|(cycle, _)| cycle).collect())
}

/// What an assistant asks with its token, of which `hash` is the digest.
pub(crate) async fn ask(writer: &PgPool, hash: &str, sent: &Value) -> Result<Value, Error> {
    let days = scalar("SELECT public.kamille_api_connector_whoop($1,$2)");
    Ok(days.bind(hash).bind(sent).fetch_one(writer).await?)
}
