//! One function for each area of the app.
use super::{data::*, *};
use crate::integration_key::Key;
use serde_json::json;
use std::collections::BTreeMap;

/// Days with food, days with a workout, and tasks done in a week.
const FOOD_TARGET: i32 = 6;
const WORKOUT_TARGET: i32 = 4;
const TASK_TARGET: i32 = 12;
/// The name of the Whoop connection within the seed.
pub(super) const WHOOP: &str = "whoop import";
const HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// The week away: no gym, no tasks, long walks.
const AWAY: std::ops::RangeInclusive<i64> = 44..=50;

fn hundredths(value: f64) -> i32 {
    (value * 100.0).round() as i32
}
fn uuid(value: &Value) -> Result<Uuid> {
    value
        .as_str()
        .and_then(|v| v.parse().ok())
        .ok_or_else(|| "A function answered without an ID.".into())
}

/// What happened on one day, so that sleep, food and training fit together.
struct Day {
    ago: i64,
    date: NaiveDate,
    sport: Option<Sport>,
}
#[derive(Clone, Copy, PartialEq)]
enum Sport {
    Run,
    LongRun,
    Ride,
    Walk,
    Upper,
    Lower,
    Hike,
}
impl Sport {
    /// Whoop's name, its strain and the energy used.
    fn load(self) -> (&'static str, f64, i64) {
        match self {
            Self::Run => ("running", 11.2, 390),
            Self::LongRun => ("running", 15.1, 720),
            Self::Ride => ("cycling", 12.4, 510),
            Self::Walk => ("walking", 5.6, 170),
            Self::Upper => ("weightlifting", 8.1, 260),
            Self::Lower => ("weightlifting", 9.9, 330),
            Self::Hike => ("hiking", 12.8, 690),
        }
    }
    /// Minutes after midnight, and how long.
    fn when(self) -> (i64, i64) {
        match self {
            Self::Run => (494, 29),
            Self::LongRun => (500, 62),
            Self::Ride => (990, 55),
            Self::Walk => (1160, 35),
            Self::Upper => (1090, 52),
            Self::Lower => (630, 56),
            Self::Hike => (590, 170),
        }
    }
}

impl Seeder {
    pub(super) async fn fill(&mut self) -> Result<()> {
        let days = self.plan();
        self.keep_catalogue(self.now).await?;
        self.sleep(&days).await?;
        self.note("demoSeed", json!(self.seed.to_string())).await?;
        self.training(&days).await?;
        self.body().await?;
        self.food(&days).await?;
        self.tasks().await?;
        self.books().await?;
        self.films().await?;
        self.music().await?;
        self.friends().await?;
        self.streak().await?;
        self.keep_catalogue(NEVER.into()).await?;
        backdate(self).await
    }

    fn plan(&self) -> Vec<Day> {
        let mut random = self.random("plan");
        (0..=DAYS)
            .rev()
            .map(|ago| {
                let date = self.day(ago);
                let skipped = random.chance(9);
                let usual = match date.weekday().num_days_from_monday() {
                    0 => Some(Sport::Walk),
                    1 => Some(Sport::Run),
                    2 => Some(Sport::Upper),
                    3 => Some(Sport::Ride),
                    5 => Some(Sport::LongRun),
                    6 => Some(Sport::Lower),
                    _ => None,
                };
                let sport = if AWAY.contains(&ago) {
                    (ago % 2 == 0).then_some(Sport::Hike)
                } else {
                    usual.filter(|_| !skipped)
                };
                Day { ago, date, sport }
            })
            .collect()
    }

    /// Through the function that stores a Whoop import. The dashboard shows
    /// recovery and sleep only while Whoop is connected, so the connection
    /// stays, marked as one that is waiting to be erased: the worker passes
    /// over a connected account with that mark, and "Disconnect" still works.
    async fn sleep(&mut self, days: &[Day]) -> Result<()> {
        let mut random = self.random("sleep");
        // When each night began, in minutes after the midnight before the day.
        let nights = days
            .iter()
            .map(|day| {
                let late = matches!(day.date.weekday().num_days_from_monday(), 4 | 5);
                let began = -random.between(25, 75) + if late { random.between(10, 55) } else { 0 };
                (began, random.between(415, 510) - if late { 35 } else { 0 })
            })
            .collect::<Vec<_>>();
        let mut rows = Vec::new();
        for (i, day) in days.iter().enumerate() {
            let (began, bed) = nights[i];
            if !self.past(day.date, began + bed) {
                break;
            }
            let start = self.at(day.date, began);
            let next = days
                .get(i + 1)
                .map(|d| self.at(d.date, nights[i + 1].0))
                .filter(|at| *at <= self.now);
            let awake = random.between(18, 42);
            let asleep = bed - awake;
            let deep = asleep * random.between(17, 24) / 100;
            let rem = asleep * random.between(19, 26) / 100;
            let strain_before = i
                .checked_sub(1)
                .and_then(|n| days[n].sport)
                .map_or(4.0, |s| s.load().1);
            let recovery = (68.0 + (asleep - 430) as f64 * 0.32 - (strain_before - 8.0) * 2.1
                + random.between(-13, 15) as f64)
                .clamp(24.0, 97.0)
                .round();
            // The day is still going on: count only what is over.
            let done = day.sport.filter(|s| {
                let (at, minutes) = s.when();
                self.past(day.date, at + minutes)
            });
            let (strain, burned) = done.map_or((4.4, 0), |s| (s.load().1, s.load().2));
            let steps = random.between(5200, 8800)
                + match done {
                    Some(Sport::Run) => 5400,
                    Some(Sport::LongRun) => 10_800,
                    Some(Sport::Walk) => 4100,
                    Some(Sport::Hike) => 14_600,
                    _ => 0,
                };
            let workouts = done
                .map(|s| {
                    let (at, minutes) = s.when();
                    json!([{"id":format!("demo-{}-workout",day.date),"sportName":s.load().0,
                        "start":iso(self.at(day.date,at)),"end":iso(self.at(day.date,at+minutes)),
                        "scoreState":"SCORED","strain":s.load().1,"averageHeartRate":134,"maxHeartRate":171,
                        "kilojoule":s.load().2 as f64*4.184,"distanceMeter":null}])
                })
                .unwrap_or(json!([]));
            let minute = 60_000;
            rows.push(json!({
                "external_id":format!("demo-{}",day.date),
                "start_time":iso(start),"end_time":next.map(iso),"timezone_offset":self.zone_offset(day.date),
                "strain_state":"SCORED","strain":((strain+random.between(-9,14) as f64/10.0)*10.0).round()/10.0,
                "kilojoule":((1690+random.between(-60,90)+burned) as f64*4.184).round(),
                "avg_hr":random.between(62,71),"max_hr":if done.is_some(){random.between(158,179)}else{random.between(112,131)},
                "step_count":steps,
                "sleep_external_id":format!("demo-{}-sleep",day.date),"sleep_state":"SCORED",
                "sleep_start":iso(start),"sleep_end":iso(self.at(day.date,began+bed)),
                "performance":(asleep*100/475).min(100),"consistency":random.between(68,91),
                "efficiency":asleep*100/bed,"respiratory_rate":random.between(142,156) as f64/10.0,
                "in_bed_milli":bed*minute,"awake_milli":awake*minute,"light_milli":(asleep-deep-rem)*minute,
                "slow_wave_milli":deep*minute,"rem_milli":rem*minute,"no_data_milli":0,
                "disturbance_count":random.between(4,13),"sleep_cycle_count":asleep/95,
                "sleep_needed":{"baseline_milli":475*minute,"need_from_sleep_debt_milli":0,
                    "need_from_recent_strain_milli":0,"need_from_recent_nap_milli":0},
                "recovery_state":"SCORED","recovery_score":recovery as i64,
                "resting_hr":(58.0-(recovery-60.0)*0.09).round() as i64,
                "hrv_rmssd":((52.0+(recovery-60.0)*0.55+random.between(-40,40) as f64/10.0)*10.0).round()/10.0,
                "spo2":random.between(955,982) as f64/10.0,"skin_temp_c":random.between(331,345) as f64/10.0,
                "user_calibrating":false,"naps":[],"workouts":workouts,
            }));
        }
        let account = self.id(WHOOP);
        let run = self.import(account, "whoop", &[]).await?;
        let save = json!({"run":run,"credential":null,"days":rows,"body":{"items":[]},"skipped":0,"next":{}});
        self.worker("kamille_worker_whoop", account, "save", save)
            .await?;
        self.finish_import(account).await?;
        // Written directly, because only a disconnect sets this mark.
        self.run(
            "UPDATE public.integration_accounts SET settings='{\"whoopErasurePending\":\"demo\"}'
              WHERE user_id=$1 AND provider_slug='whoop'",
        )
        .await?;
        Ok(())
    }

    /// Leave no trace of a sync that did not happen: the app then says that the
    /// service was never synced. Without a "sync state" row the Spotify worker
    /// never asks for anything on behalf of this account. Written directly,
    /// because the app keeps its sync history until the account goes.
    async fn finish_import(&mut self, account: Uuid) -> Result<()> {
        for table in ["integration_sync_runs", "integration_sync_state"] {
            sqlx::query(&format!("DELETE FROM public.{table} WHERE account_id=$1"))
                .bind(account)
                .execute(&mut *self.tx)
                .await
                .map_err(database)?;
        }
        sqlx::query("UPDATE public.integration_accounts SET last_synced_at=NULL WHERE id=$1")
            .bind(account)
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        Ok(())
    }

    /// Begin an import as the worker does. Written directly, because the
    /// function that connects a service takes the service's keys. There are
    /// none here, so no worker could sign in anywhere with this connection.
    async fn import(&mut self, account: Uuid, service: &str, scopes: &[&str]) -> Result<Uuid> {
        let run = self.id(&format!("{service} run"));
        sqlx::query(
            "INSERT INTO public.integration_accounts(id,user_id,provider_slug,external_account_id,status,scopes,created_at,updated_at)
             VALUES($1,$2,$3,'demo','connected',$4,timezone('utc',now()),timezone('utc',now()))",
        )
        .bind(account)
        .bind(&self.user)
        .bind(service)
        .bind(scopes)
        .execute(&mut *self.tx)
        .await
        .map_err(database)?;
        sqlx::query(
            "INSERT INTO public.integration_sync_runs(id,account_id,status,trigger,started_at,created_at,updated_at)
             VALUES($1,$2,'running','manual',timezone('utc',now()),timezone('utc',now()),timezone('utc',now()))",
        )
        .bind(run)
        .bind(account)
        .execute(&mut *self.tx)
        .await
        .map_err(database)?;
        Ok(run)
    }
    async fn worker(
        &mut self,
        name: &str,
        account: Uuid,
        step: &str,
        data: Value,
    ) -> Result<Value> {
        sqlx::query_scalar::<_, Option<Value>>(&format!("SELECT public.{name}($1,$2,$3)"))
            .bind(account)
            .bind(step)
            .bind(data)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(|e| format!("{name}: {}", database(e)))?
            .ok_or_else(|| format!("{name} refused the demo data: {step}"))
    }

    async fn training(&mut self, days: &[Day]) -> Result<()> {
        let mut random = self.random("training");
        let names = UPPER.iter().chain(LOWER).map(|l| l.0).collect::<Vec<_>>();
        let exercises = sqlx::query_as::<_, (String, Uuid)>(
            "SELECT name,id FROM public.exercises WHERE source='catalog' AND user_id IS NULL
               AND deleted_at IS NULL AND name=ANY($1)",
        )
        .bind(&names)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(database)?
        .into_iter()
        .collect::<BTreeMap<_, _>>();
        if let Some(missing) = names.iter().find(|n| !exercises.contains_key(**n)) {
            return Err(format!(
                "The exercise catalogue has no \"{missing}\". Run the migrations first."
            ));
        }
        for (name, lifts) in [("Upper body", UPPER), ("Lower body", LOWER)] {
            let items = lifts
                .iter()
                .map(|&(lift, start, gain, reps, sets)| {
                    let set = |reps: Option<u64>, seconds: Option<u64>| {
                        json!({"setType":null,"reps":reps,"repRangeStart":null,"repRangeEnd":null,
                            "weightKg":(start>0.0).then(||format!("{:.2}",weight(start+gain*17.0))),
                            "durationSec":seconds,"distanceM":null})
                    };
                    let set = if lift == "Plank" { set(None, Some(reps)) } else { set(Some(reps), None) };
                    json!({"exerciseId":exercises[lift],"restSeconds":120,"notes":null,"supersetId":null,"sets":vec![set;sets]})
                })
                .collect::<Vec<_>>();
            let id = self.id(&format!("routine {name}"));
            call!(
                self,
                self.user.clone(),
                "kamille_api_save_routine",
                "create",
                id,
                json!({"name":name,"notes":null,"exercises":items})
            );
        }
        for day in days {
            let Some(sport) = day.sport else { continue };
            let (at, mut minutes) = sport.when();
            let week = ((DAYS - day.ago) / 7) as f64;
            let id = self.id(&format!("workout {}", day.date));
            let note = random.chance(22).then(|| *random.pick(NOTES));
            let wobble = random.between(-6, 8) as f64 / 100.0;
            minutes += random.between(-3, 4);
            let begin = at + random.between(-12, 14);
            // The app refuses a workout that has not ended yet.
            if !self.past(day.date, begin + minutes) {
                continue;
            }
            let start = self.at(day.date, begin);
            let end = start + TimeDelta::minutes(minutes);
            if let Sport::Upper | Sport::Lower = sport {
                let (name, lifts) = if sport == Sport::Upper {
                    ("Upper body", UPPER)
                } else {
                    ("Lower body", LOWER)
                };
                let mut items = Vec::new();
                for &(lift, base, gain, reps, sets) in lifts {
                    let load = weight(base + gain * week);
                    let mut done = Vec::new();
                    if base > 30.0 {
                        done.push(set(
                            Some("warmup"),
                            Some(weight(load * 0.6)),
                            Some(10),
                            None,
                        ));
                    }
                    for n in 0..sets as i64 {
                        // A little less in the last set, now and then one more.
                        let tired = n / 2 - i64::from(random.chance(25));
                        if lift == "Plank" {
                            done.push(set(
                                None,
                                None,
                                None,
                                Some(reps as i64 + (week as i64) * 2 - n * 5),
                            ));
                        } else if base == 0.0 {
                            done.push(set(
                                None,
                                None,
                                Some((reps as i64 + week as i64 / 4 - tired).max(1)),
                                None,
                            ));
                        } else {
                            done.push(set(
                                None,
                                Some(load),
                                Some((reps as i64 - tired).max(1)),
                                None,
                            ));
                        }
                    }
                    items.push(json!({"exerciseId":exercises[lift],"sets":done}));
                }
                call!(
                    self,
                    self.user.clone(),
                    "kamille_api_workout_log",
                    "create",
                    id,
                    json!({"title":name,"notes":note,"sport":"strength","visibility":"followers","startTime":iso(start),
                        "durationSec":minutes*60,"distanceM":null,"avgHr":null,"exercises":items,"live":null})
                );
            } else {
                let grown = 1.0 + week * 0.016 + wobble;
                let (kind, titles, meters, climb, heart) = match sport {
                    Sport::Run => ("run", RUNS, 4_250.0 * grown, 38, 148),
                    Sport::LongRun => ("run", LONG_RUNS, 8_200.0 * grown, 140, 152),
                    Sport::Ride => ("ride", RIDES, 17_400.0 * grown, 165, 138),
                    Sport::Walk => ("walk", WALKS, 3_100.0 * (1.0 + wobble), 22, 98),
                    _ => (
                        "hike",
                        &["Up on the cliffs", "To the lighthouse and back"][..],
                        11_600.0 * (1.0 + wobble),
                        410,
                        121,
                    ),
                };
                let title = *random.pick(titles);
                call!(
                    self,
                    self.user.clone(),
                    "kamille_api_manual_activity",
                    id,
                    json!({"sport":kind,"visibility":"followers","title":title,"notes":note,
                        "startTime":iso(start),"endTime":iso(end),"durationSec":minutes*60+random.between(-25,30),
                        "distanceM":meters.round() as i64,"elevationGainM":climb+random.between(-15,20),
                        "caloriesKcal":sport.load().2+random.between(-30,40),"avgHr":heart+random.between(-5,6),
                        "maxHr":heart+random.between(14,26),"rpe":random.between(4,8)})
                );
            }
            self.notes.push((id, end));
        }
        Ok(())
    }

    async fn body(&mut self) -> Result<()> {
        let mut random = self.random("body");
        for ago in (0..=DAYS)
            .rev()
            .filter(|ago| ago % 3 == 0 && !AWAY.contains(ago))
        {
            if !self.past(self.day(ago), 440) {
                continue;
            }
            let through = (DAYS - ago) as f64 / DAYS as f64;
            let mut items = vec![measure(
                "Weight",
                "weight",
                65.4 - 2.3 * through + random.between(-4, 4) as f64 / 10.0,
                "kg",
            )];
            if ago % 30 == 0 {
                items.push(measure("Waist", "length", 76.5 - 2.6 * through, "cm"));
                items.push(measure("Hips", "length", 98.0 - 1.4 * through, "cm"));
                items.push(measure("Upper arm", "length", 28.0 + 0.9 * through, "cm"));
            }
            let id = self.id(&format!("check-in {ago}"));
            let key = self.id(&format!("check-in {ago} key"));
            call!(
                self,
                self.user.clone(),
                "kamille_api_write_body_check",
                "create",
                id,
                self.day(ago),
                true,
                None::<&str>,
                json!(items),
                key,
                HASH
            );
        }
        Ok(())
    }

    async fn food(&mut self, days: &[Day]) -> Result<()> {
        let user = self.user.clone();
        let first = self.day(DAYS);
        // A person who forces the seed may have a plan already. Leave it alone.
        if !self.has_plan().await? {
            let plan = call!(
                self,
                &user,
                "kamille_api_direct_plan",
                first,
                json!({"sex":"female","birthYear":1991,"heightTenths":1685,"activityLevel":"active",
                    "initialExpenditureKcal":2250,"checkinDayOfWeek":1,"minValidDayKcal":900,
                    "timelineStartHour":6,"timelineEndHour":22}),
                None::<i32>,
                json!({"goalType":"lose","rateMilliPct":250,"weightCentiKg":6250})
            );
            let goal = self
                .keep_id("nutrition_goals", uuid(&plan["goal"]["id"])?, "goal")
                .await?;
            let profile: Uuid =
                sqlx::query_scalar("SELECT id FROM public.nutrition_profiles WHERE user_id=$1")
                    .bind(&user)
                    .fetch_one(&mut *self.tx)
                    .await
                    .map_err(database)?;
            self.keep_id("nutrition_profiles", profile, "profile")
                .await?;
            let program = call!(
                self,
                &user,
                "kamille_api_direct_program",
                first,
                goal,
                "manual",
                "high",
                "balanced",
                json!({"caloriesKcal":2050,"proteinG":125,"carbsG":234,"fatG":68,"fiberG":28})
            );
            self.keep_id("nutrition_programs", uuid(&program)?, "program")
                .await?;
            self.quiet_check_in().await?;
        }
        let mut foods = BTreeMap::new();
        for food in FOODS {
            let id = self.id(&format!("food {}", food.key));
            let key = self.id(&format!("food {} key", food.key));
            let [kcal, protein, carbs, fat, fiber] = food.per100.map(hundredths);
            call!(
                self,
                &user,
                "kamille_api_write_custom_food",
                "create",
                id,
                food.name,
                None::<&str>,
                None::<&str>,
                food.serving,
                food.grams,
                kcal,
                protein,
                carbs,
                fat,
                fiber,
                food.drink.then_some(10_000),
                false,
                key,
                HASH
            );
            foods.insert(food.key, id);
        }
        let mut dinners = Vec::new();
        for (i, recipe) in RECIPES.iter().enumerate() {
            let draft = recipe_draft(recipe, &foods, if i < 3 { "followers" } else { "private" });
            let saved = call!(
                self,
                &user,
                "kamille_api_save_recipe",
                "create",
                None::<Uuid>,
                draft
            );
            let food: Uuid = sqlx::query_scalar("SELECT food_id FROM public.recipes WHERE id=$1")
                .bind(uuid(&saved["id"])?)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(database)?;
            dinners.push(food);
        }

        let mut random = self.random("food");
        for day in days {
            // A few days are missing or half finished, as in a real log.
            let forgot = random.chance(4);
            let half = random.chance(5);
            let dinner = *random.pick(&dinners);
            let trained = day.sport.is_some();
            let meals = [
                (7, *random.pick(BREAKFASTS), true),
                (12, *random.pick(LUNCHES), !half),
                (
                    16,
                    *random.pick(SNACKS),
                    !half && random.chance(if trained { 95 } else { 70 }),
                ),
                (21, SNACKS[2], !half && random.chance(35)),
            ];
            let coffees = random.between(1, 2);
            let glasses = random.between(3, 6);
            let serving = if trained { 125 } else { 100 };
            if forgot {
                continue;
            }
            for (hour, meal, eaten) in meals {
                if !eaten || !self.past(day.date, hour * 60) {
                    continue;
                }
                let mut rows = meal
                    .iter()
                    .map(|&(key, servings)| {
                        self.portion(day.date, hour, key, foods[key], hundredths(servings))
                    })
                    .collect::<Vec<_>>();
                if hour == 7 {
                    rows.push(self.portion(day.date, hour, "coffee", foods["coffee"], 100));
                } else if hour == 16 && coffees > 1 {
                    rows.push(self.portion(day.date, hour, "tea", foods["tea"], 100));
                }
                call!(
                    self,
                    &user,
                    "kamille_api_nutrition_batch",
                    "batch",
                    day.date,
                    hour as i32,
                    json!(rows)
                );
            }
            if !half && self.past(day.date, 19 * 60) {
                let row = self.portion(day.date, 19, "dinner", dinner, serving);
                call!(
                    self,
                    &user,
                    "kamille_api_nutrition_batch",
                    "batch",
                    day.date,
                    19,
                    json!([row])
                );
            }
            for n in 0..glasses {
                let minute = 450 + n * 145 + random.between(0, 50);
                let amount = *random.pick(&[2500, 2500, 3300, 5000]);
                if !self.past(day.date, minute) {
                    continue;
                }
                let id = self.id(&format!("water {} {n}", day.date));
                let key = self.id(&format!("water {} {n} key", day.date));
                call!(
                    self,
                    &user,
                    "kamille_api_log_water",
                    id,
                    day.date,
                    (minute / 60) as i32,
                    (minute % 60) as i32,
                    amount,
                    None::<&str>,
                    key,
                    HASH
                );
            }
            let note = match day.ago {
                44 => Some("Last day of the trip. Ate everything."),
                12 => Some("Hungry all day after the long run."),
                _ => None,
            };
            // A person who forces the seed may have described the day already.
            let described = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT FROM public.nutrition_days WHERE user_id=$1 AND local_date=$2)",
            )
            .bind(&user)
            .bind(day.date)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
            if day.ago > 0 && (half || note.is_some()) && !described {
                call!(
                    self,
                    &user,
                    "kamille_api_write_nutrition_day",
                    day.date,
                    if half { "incomplete" } else { "normal" },
                    true,
                    note,
                    None::<Uuid>,
                    None::<&str>
                );
                let id: Uuid = sqlx::query_scalar(
                    "SELECT id FROM public.nutrition_days WHERE user_id=$1 AND local_date=$2",
                )
                .bind(&user)
                .bind(day.date)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(database)?;
                self.keep_id("nutrition_days", id, &format!("day {}", day.date))
                    .await?;
            }
        }
        Ok(())
    }

    /// The plan makes a check-in due every week, about which the app sends mail,
    /// a push message and a notice. Nobody wants those for an invented plan.
    async fn quiet_check_in(&mut self) -> Result<()> {
        let user = self.user.clone();
        let before = sqlx::query_scalar::<_, Value>(
            "SELECT jsonb_build_object('email',p#>'{notifications,checkInReady}','inApp',p#>'{notifications,inApp,checkInReady}')
               FROM (SELECT (SELECT preferences FROM public.user_preferences WHERE user_id=$1) AS p) x",
        )
        .bind(&user)
        .fetch_one(&mut *self.tx)
        .await
        .map_err(database)?;
        call!(
            self,
            &user,
            "kamille_api_write_notification_preferences",
            json!({"checkInReady":false,"inApp":{"checkInReady":false}}),
            None::<Uuid>,
            None::<&str>
        );
        self.note("demoNotice", before).await
    }

    fn portion(
        &self,
        date: NaiveDate,
        hour: i64,
        name: &str,
        food: Uuid,
        hundredths: i32,
    ) -> Value {
        json!({"kind":"food","id":self.id(&format!("food {date} {hour} {name}")),"foodId":food,"servingLabel":null,
            "quantity":f64::from(hundredths)/100.0,"quantity100":hundredths,"volumeMl10":null})
    }

    async fn task(&mut self, name: &str, mut data: Value) -> Result<Uuid> {
        let id = self.id(&format!("task {name}"));
        data["newId"] = json!(id);
        call!(
            self,
            self.user.clone(),
            "kamille_api_local_task",
            "create",
            None::<Uuid>,
            data
        );
        Ok(id)
    }

    /// The ID for a project or section, and whether it exists. A removal keeps one
    /// that has the person's own tasks, and a refresh goes on using it. If it was
    /// deleted, archived or moved since, it stays as it is and a new one is made.
    async fn kept(
        &mut self,
        table: &str,
        name: &str,
        project: Option<Uuid>,
    ) -> Result<(Uuid, bool)> {
        let place = if project.is_some() {
            "project_id"
        } else {
            "$2"
        };
        for n in 1.. {
            let id = if n == 1 {
                self.id(name)
            } else {
                self.id(&format!("{name} {n}"))
            };
            let usable = sqlx::query_scalar::<_, bool>(&format!(
                "SELECT deleted_at IS NULL AND archived_at IS NULL AND {place} IS NOT DISTINCT FROM $2::uuid
                   FROM public.{table} WHERE id=$1"
            ))
            .bind(id)
            .bind(project)
            .fetch_optional(&mut *self.tx)
            .await
            .map_err(database)?;
            match usable {
                None => return Ok((id, false)),
                Some(true) => return Ok((id, true)),
                Some(false) => (),
            }
        }
        unreachable!("an account has a limited number of projects")
    }

    /// A label comes into being with the first task that has it.
    async fn labels(&mut self) -> Result<Vec<(Uuid, String)>> {
        sqlx::query_as("SELECT id,name FROM public.task_labels WHERE user_id=$1")
            .bind(&self.user)
            .fetch_all(&mut *self.tx)
            .await
            .map_err(database)
    }

    async fn tasks(&mut self) -> Result<()> {
        let user = self.user.clone();
        let own_labels = self.labels().await?;
        let mut random = self.random("tasks");
        // The app makes an Inbox when it is first opened. Use it if it exists.
        let inbox: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM public.task_projects WHERE user_id=$1 AND is_inbox AND deleted_at IS NULL",
        ).bind(&user).fetch_optional(&mut *self.tx).await.map_err(database)?;
        let inbox = match inbox {
            Some(id) => id,
            None => {
                let made = call!(self, &user, "kamille_api_ensure_inbox");
                self.keep_id("task_projects", uuid(&made)?, "project inbox")
                    .await?
            }
        };
        let mut projects = BTreeMap::from([("inbox", inbox)]);
        for (key, name, color, favorite) in [
            ("home", "Home", "green", true),
            ("work", "Work", "blue", true),
            ("training", "Training", "orange", false),
            ("trip", "Lisbon in spring", "yellow", false),
        ] {
            let (id, kept) = self
                .kept("task_projects", &format!("project {key}"), None)
                .await?;
            projects.insert(key, id);
            if kept {
                continue;
            }
            call!(
                self,
                &user,
                "kamille_api_task_structure",
                "project",
                None::<Uuid>,
                json!({"name":name,"color":color,"isFavorite":favorite,"newId":id})
            );
        }
        let mut sections = BTreeMap::new();
        for (project, name) in [
            ("work", "This week"),
            ("work", "Later"),
            ("trip", "Before we go"),
            ("trip", "While we are there"),
        ] {
            let (id, kept) = self
                .kept(
                    "task_sections",
                    &format!("section {name}"),
                    Some(projects[project]),
                )
                .await?;
            sections.insert(name, id);
            if kept {
                continue;
            }
            call!(
                self,
                &user,
                "kamille_api_task_structure",
                "section",
                None::<Uuid>,
                json!({"name":name,"projectId":projects[project],"newId":id})
            );
        }

        let mut created = Vec::new();
        for ago in (1..=DAYS).rev() {
            if AWAY.contains(&ago) {
                continue;
            }
            for n in 0..random.between(0, 2) {
                let (project, text, priority) = *random.pick(DONE);
                let minute = random.between(540, 1260);
                let id = self
                    .task(
                        &format!("done {ago} {n}"),
                        json!({"content":text,"projectId":projects[project],"priority":priority,
                        "due":{"date":self.day(ago),"string":self.day(ago)}}),
                    )
                    .await?;
                self.close(id, self.at(self.day(ago), minute), None).await?;
                created.push((
                    id,
                    self.at(self.day(ago), minute) - TimeDelta::hours(random.between(3, 90)),
                ));
            }
        }
        for (n, &(project, text, priority)) in DONE_TODAY.iter().enumerate() {
            let id = self
                .task(
                    &format!("today {n}"),
                    json!({"content":text,"projectId":projects[project],"priority":priority,
                    "due":{"date":self.today,"string":"today"}}),
                )
                .await?;
            let minute = 505 + n as i64 * 95;
            if self.past(self.today, minute) {
                self.close(id, self.at(self.today, minute), None).await?;
            }
            created.push((id, self.at(self.day(1), 1200)));
        }
        // Repeating tasks move to their next day each time they are done.
        for (name, project, text, step, start, time, minute) in [
            ("vitamins", "home", "every day", 1, DAYS, Some("08:00"), 485),
            ("plants", "home", "every sunday", 7, DAYS, None, 640),
            (
                "review",
                "work",
                "every friday",
                7,
                DAYS,
                Some("16:00"),
                985,
            ),
            ("rent", "home", "every month", 0, DAYS, None, 600),
        ] {
            let content = match name {
                "vitamins" => "Take vitamins",
                "plants" => "Water the plants",
                "review" => "Weekly review",
                _ => "Pay the rent",
            };
            let mut due = self.day(start);
            match name {
                "plants" => due = monday(due) + Days::new(6),
                "review" => {
                    due = monday(due)
                        + Days::new(if due.weekday().num_days_from_monday() > 4 {
                            11
                        } else {
                            4
                        })
                }
                "rent" => due = next_month(due),
                _ => (),
            }
            let id = self.task(name,
                json!({"content":content,"projectId":projects[project],"priority":if name=="rent"{4}else{1},
                    "due":{"date":due,"time":time,"string":text,
                        "repeat":{"until":null,"anchorDay":(name=="rent").then_some(1)}}})).await?;
            created.push((id, self.at(self.day(DAYS), 420)));
            let mut version = 1;
            while self.past(due, minute + 20) {
                let next = if step == 0 {
                    next_month(due)
                } else {
                    due + Days::new(step)
                };
                let at = self.at(due, minute + random.between(0, 20));
                self.close(id, at, Some((next, time, version))).await?;
                version += 1;
                due = next;
            }
        }
        for (n, &(project, section, text, notes, priority, ahead, time, labels)) in
            OPEN.iter().enumerate()
        {
            let mut data = json!({"content":text,"description":notes,"projectId":projects[project],
                "priority":priority,"labels":labels});
            if let Some(section) = section {
                data["sectionId"] = json!(sections[section]);
            }
            if let Some(ahead) = ahead {
                let date = self.day(-ahead);
                data["due"] = json!({"date":date,"time":time,"string":date});
            }
            let id = self.task(&format!("open {n}"), data).await?;
            created.push((
                id,
                self.at(self.day(random.between(3, 16)), random.between(560, 1180)),
            ));
        }
        let packing = self.task("packing",
            json!({"content":"Pack","description":"Hand luggage only.","projectId":projects["trip"],
                "sectionId":sections["Before we go"],"priority":2,
                "due":{"date":self.day(-13),"string":self.day(-13)}})).await?;
        created.push((packing, self.at(self.day(9), 1100)));
        for (n, item) in PACKING.iter().enumerate() {
            let id = self
                .task(
                    &format!("packing {n}"),
                    json!({"content":item,"parentTaskId":packing}),
                )
                .await?;
            created.push((id, self.at(self.day(9), 1100)));
            if n == 2 {
                self.close(id, self.at(self.day(3), 1130), None).await?;
            }
        }
        for (id, name) in self.labels().await? {
            if own_labels.iter().any(|(own, _)| *own == id) {
                continue;
            }
            self.keep_id("task_labels", id, &format!("label {name}"))
                .await?;
        }
        let (ids, stamps): (Vec<_>, Vec<_>) = created.into_iter().unzip();
        // Written directly, because a new task is always created now. Without
        // this, the history would show tasks that were done before they existed.
        sqlx::query("UPDATE public.tasks t SET created_at=v.at FROM unnest($1::uuid[],$2::timestamp[]) v(id,at) WHERE t.id=v.id")
            .bind(ids).bind(stamps).execute(&mut *self.tx).await.map_err(database)?;

        if !self.exists("SELECT EXISTS (SELECT FROM public.user_preferences WHERE user_id=$1 AND preferences?'weeklyGoals')").await? {
            let week = monday(self.day(DAYS)) + Days::new(7);
            for (goal, target) in [("food", FOOD_TARGET), ("workouts", WORKOUT_TARGET)] {
                call!(self, &user, "kamille_api_write_weekly_goal", week, json!({"goal":goal,"target":target}));
            }
            call!(self, &user, "kamille_api_local_target", week, TASK_TARGET);
            let goals = sqlx::query_scalar(
                "SELECT (preferences->'weeklyGoals')-'pausedWeeks' FROM public.user_preferences WHERE user_id=$1",
            )
            .bind(&user)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
            self.note("demoGoals", goals).await?;
        }
        Ok(())
    }

    async fn close(
        &mut self,
        id: Uuid,
        at: NaiveDateTime,
        next: Option<(NaiveDate, Option<&str>, i32)>,
    ) -> Result<()> {
        let mut data = json!({"completedAt":iso(at)});
        if let Some((date, time, version)) = next {
            data["next"] = json!({"date":date,"time":time});
            data["baseVersion"] = json!(version);
        }
        let reply = call!(
            self,
            self.user.clone(),
            "kamille_api_local_task",
            "close",
            id,
            data
        );
        reply["body"]["completion"]
            .is_object()
            .then_some(())
            .ok_or_else(|| "kamille_api_local_task did not complete a task".into())
    }

    async fn book(
        &mut self,
        // The account, and its name within the seed.
        (who, name): (&str, &str),
        index: usize,
        status: &str,
        start: NaiveDate,
        finish: Option<NaiveDate>,
        edit: Value,
    ) -> Result<()> {
        let (title, author, year, pages) = BOOKS[index];
        let number = CATALOGUE + 1 + index as i32;
        // The function that stores a search result of the book provider.
        sqlx::query("SELECT public.kamille_worker_book_cache($1,true,timezone('utc',clock_timestamp()))")
            .bind(json!({"id":number,"title":title,"authors":[author],"pageCount":pages,"releaseYear":year}))
            .execute(&mut *self.tx).await.map_err(database)?;
        let book: Uuid =
            sqlx::query_scalar("SELECT id FROM public.books WHERE hardcover_book_id=$1")
                .bind(number)
                .fetch_one(&mut *self.tx)
                .await
                .map_err(database)?;
        let opened = if finish.is_some() || status == "paused" {
            "currently_reading"
        } else {
            status
        };
        call!(
            self,
            who,
            "kamille_api_add_book",
            book,
            number,
            opened,
            start,
            None::<NaiveDate>
        );
        let key = |step: &str| format!("book {name} {index} {step}");
        let page = edit["page"].clone();
        if !page.is_null() {
            let receipt = self.id(&key("progress"));
            call!(
                self,
                who,
                "kamille_api_app_reading",
                number,
                "progress",
                json!({"unit":"page","value":page}),
                receipt,
                HASH
            );
        }
        if status != opened {
            let receipt = self.id(&key("status"));
            call!(
                self,
                who,
                "kamille_api_set_book_status",
                number,
                None::<Uuid>,
                status,
                finish.unwrap_or(self.today),
                self.today,
                None::<i32>,
                receipt,
                HASH
            );
        }
        let mut change = json!({"visibility":"followers","addedOn":start.min(self.day(1))});
        for field in ["rating", "review"] {
            if !edit[field].is_null() && edit[field] != "" {
                change[field] = edit[field].clone();
            }
        }
        let receipt = self.id(&key("edit"));
        call!(
            self,
            who,
            "kamille_api_app_reading",
            number,
            "edit",
            change,
            receipt,
            HASH
        );
        Ok(())
    }

    async fn books(&mut self) -> Result<()> {
        let user = self.user.clone();
        for (i, &(started, finished, rating, review)) in READ.iter().enumerate() {
            self.book(
                (&user, "own"),
                i,
                "read",
                self.day(started),
                Some(self.day(finished)),
                json!({"rating":rating,"review":review}),
            )
            .await?;
        }
        self.book(
            (&user, "own"),
            7,
            "currently_reading",
            self.day(15),
            None,
            json!({"page":412}),
        )
        .await?;
        self.book(
            (&user, "own"),
            8,
            "currently_reading",
            self.day(6),
            None,
            json!({"page":96}),
        )
        .await?;
        self.book(
            (&user, "own"),
            9,
            "paused",
            self.day(80),
            None,
            json!({"page":318}),
        )
        .await?;
        self.book(
            (&user, "own"),
            10,
            "did_not_finish",
            self.day(112),
            None,
            json!({}),
        )
        .await?;
        for (i, ago) in [(11, 7), (12, 15), (13, 33), (14, 52), (15, 71)] {
            self.book(
                (&user, "own"),
                i,
                "want_to_read",
                self.day(ago),
                None,
                json!({}),
            )
            .await?;
        }
        Ok(())
    }

    /// Store a title as the film provider's worker does.
    async fn title(&mut self, kind: &str, number: i32, data: Value) -> Result<Uuid> {
        sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT public.kamille_worker_screen_detail($1,$2,$3,timezone('utc',clock_timestamp()))",
        )
        .bind(kind).bind(CATALOGUE + number).bind(data)
        .fetch_one(&mut *self.tx).await.map_err(database)?
        .ok_or_else(|| "A demo title could not be stored.".into())
    }
    async fn film(&mut self, index: usize) -> Result<Uuid> {
        let (title, year, minutes, genre, about) = FILMS[index];
        self.title(
            "movie",
            1 + index as i32,
            json!({"title":title,"year":year,"release_date":format!("{year}-01-01"),
            "runtime_minutes":minutes,"overview":about,"original_language":"en",
            "genres":[{"id":1+index,"name":genre}],"top_cast":[]}),
        )
        .await
    }
    async fn watched(
        &mut self,
        (who, name): (&str, &str),
        index: usize,
        ago: i64,
        rating: i32,
        review: &str,
        favorite: bool,
    ) -> Result<Uuid> {
        let film = self.film(index).await?;
        let id = self.id(&format!("film {name} {index}"));
        call!(
            self,
            who,
            "kamille_api_log_watch",
            film,
            None::<Uuid>,
            json!({"id":id,"watchedOn":self.day(ago),"rating":rating,"review":(!review.is_empty()).then_some(review),
                "tags":[],"liked":favorite})
        );
        let entry: Uuid = sqlx::query_scalar("SELECT entry_id FROM public.watch_logs WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
        call!(
            self,
            who,
            "kamille_api_media_watch",
            entry,
            "entry",
            json!({"visibility":"followers"})
        );
        let at = self.at(self.day(ago), 1370).min(self.now);
        // Written directly, because a film is always logged now. The feed shows
        // when it was logged, and the shelf cannot be younger than its diary.
        sqlx::query(
            "WITH log AS (UPDATE public.watch_logs SET logged_at=$2,created_at=$2 WHERE id=$1 RETURNING entry_id)
             UPDATE public.watch_entries SET created_at=least(created_at,$2) WHERE id=(SELECT entry_id FROM log)",
        )
            .bind(id)
            .bind(at)
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        Ok(entry)
    }

    async fn films(&mut self) -> Result<()> {
        let user = self.user.clone();
        let mut favorites = Vec::new();
        for (i, &(ago, rating, review, favorite)) in WATCHED.iter().enumerate() {
            let entry = self
                .watched((&user, "own"), i, ago, rating, review, favorite)
                .await?;
            if favorite {
                favorites.push(entry);
            }
        }
        // A person who forces the seed may have chosen four favorites already.
        if !self.exists("SELECT EXISTS (SELECT FROM public.watch_entries WHERE user_id=$1 AND favourite_position IS NOT NULL)").await? {
            call!(
                self,
                &user,
                "kamille_api_write_top_picks",
                "movie",
                favorites,
                None::<Uuid>,
                None::<&str>
            );
        }
        for i in WATCHED.len()..FILMS.len() {
            let film = self.film(i).await?;
            call!(
                self,
                &user,
                "kamille_api_add_watch_entry",
                film,
                "watchlist"
            );
        }

        let (name, year, about) = SHOW;
        let seasons = (1..=2)
            .map(|n| {
                json!({"season_number":n,"name":format!("Season {n}"),
            "air_date":format!("{}-09-03",year+n-1),"episode_count":6})
            })
            .collect::<Vec<_>>();
        let show = self.title("tv", 1, json!({"title":name,"year":year,"release_date":format!("{year}-09-03"),
            "runtime_minutes":48,"overview":about,"original_language":"en","genres":[{"id":1,"name":"Drama"}],
            "top_cast":[],"tv_status":"Returning Series","season_count":2,"episode_count":12,"seasons":seasons})).await?;
        let entry = call!(self, &user, "kamille_api_add_watch_entry", show, "watching");
        let entry = uuid(&entry["id"])?;
        for (n, names) in EPISODES.iter().enumerate() {
            let episodes = names
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    json!({"episode_number":i+1,"name":name,
                "air_date":format!("{}-09-{:02}",year+n as i32,3+i*3),"runtime_minutes":48})
                })
                .collect::<Vec<_>>();
            let mut season = seasons[n].clone();
            season["episodes"] = json!(episodes);
            let saved: bool = sqlx::query_scalar(
                "SELECT public.kamille_worker_season($1,$2,timezone('utc',clock_timestamp()),$3)",
            )
            .bind(show)
            .bind(n as i32 + 1)
            .bind(season)
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
            if !saved {
                return Err("A demo season could not be stored.".into());
            }
        }
        for (n, ago) in [30, 29, 26, 22, 21, 16, 11, 9, 2].into_iter().enumerate() {
            let day = self.day(ago);
            call!(
                self,
                &user,
                "kamille_api_mark_episodes",
                entry,
                json!({"titleId":show,"now":iso(self.at(day,1350)),"ended":false,"watched":true,"watchedOn":day,
                    "seasonNumber":n/6+1,"episodeNumber":n%6+1,"through":false,"explicitDate":true})
            );
        }
        call!(
            self,
            &user,
            "kamille_api_media_watch",
            entry,
            "entry",
            json!({"visibility":"followers"})
        );
        Ok(())
    }

    /// Through the functions that store a Spotify import.
    async fn music(&mut self) -> Result<()> {
        // The titles are stored encrypted. Without the key the app shows no
        // music either.
        let Some(key) = Key::load() else {
            return Ok(());
        };
        let mut random = self.random("music");
        let mut items = Vec::new();
        let mut seal = |kind: &str, id: &str, detail: Value| -> Result<()> {
            let (enc, iv) = key
                .seal(&detail.to_string())
                .ok_or("Invalid INTEGRATIONS_KMS_KEY.")?;
            items.push(json!({"kind":kind,"id":id,"enc":enc,"iv":iv}));
            Ok(())
        };
        let mut songs = Vec::new();
        for (a, (artist, genre, album, titles)) in MUSIC.iter().enumerate() {
            seal(
                "artist",
                &format!("demoartist{a}"),
                json!({"name":artist,"genres":[genre]}),
            )?;
            seal("album", &format!("demoalbum{a}"), json!({"name":album}))?;
            for (t, title) in titles.iter().enumerate() {
                let id = format!("demotrack{a}x{t}");
                seal(
                    "track",
                    &id,
                    json!({"name":title,"albumId":format!("demoalbum{a}"),"artistIds":[format!("demoartist{a}")]}),
                )?;
                songs.push((a, id));
            }
        }
        for (n, (name, about)) in PLAYLISTS.iter().enumerate() {
            seal(
                "playlist",
                &format!("demolist{n}"),
                json!({"name":name,"description":about,"count":12}),
            )?;
        }
        // Everybody has favorites: the first artists come up most often.
        let mut plays = Vec::new();
        let mut total = BTreeMap::<&str, usize>::new();
        let mut by_artist = BTreeMap::<usize, usize>::new();
        for ago in (0..30).rev() {
            for (start, count) in [(500, random.between(3, 7)), (1080, random.between(4, 11))] {
                let mut minute = start + random.between(0, 40);
                for _ in 0..count {
                    let limit = random.between(4, songs.len() as i64 - 1);
                    let (artist, id) = &songs[random.between(0, limit) as usize];
                    if self.past(self.day(ago), minute) {
                        plays.push(json!({"at":millis(self.at(self.day(ago),minute)),"id":id,"source":null}));
                        *total.entry(id).or_default() += 1;
                        *by_artist.entry(*artist).or_default() += 1;
                    }
                    minute += random.between(3, 5);
                }
            }
        }
        let mut entries = Vec::new();
        for (r, range) in ["short_term", "medium_term", "long_term"]
            .into_iter()
            .enumerate()
        {
            let mut tracks = total
                .iter()
                .map(|(id, n)| (n + random.between(0, r as i64 * 9) as usize, *id))
                .collect::<Vec<_>>();
            tracks.sort_by(|a, b| b.cmp(a));
            for (position, (_, id)) in tracks.iter().take(20).enumerate() {
                entries.push(json!({"list":"track","range":range,"id":id,"position":position}));
            }
            let mut artists = by_artist
                .iter()
                .map(|(a, n)| (n + random.between(0, r as i64 * 25) as usize, *a))
                .collect::<Vec<_>>();
            artists.sort_by(|a, b| b.cmp(a));
            for (position, (_, a)) in artists.iter().enumerate() {
                entries.push(json!({"list":"artist","range":range,"id":format!("demoartist{a}"),"position":position}));
            }
        }
        for n in 0..PLAYLISTS.len() {
            entries.push(
                json!({"list":"playlist","range":"all","id":format!("demolist{n}"),"position":n}),
            );
        }
        let account = self.id("music");
        let run = self
            .import(account, "spotify", &["user-library-read"])
            .await?;
        let name = "kamille_worker_spotify";
        // The longest time that the worker may keep anything.
        let base = json!({"run":run,"credential":null,"days":183,"cursor":{}});
        let step = |extra: Value| {
            let mut data = base.clone();
            data.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            data
        };
        self.worker(
            name,
            account,
            "plays",
            step(json!({"items":items,"plays":plays})),
        )
        .await?;
        self.worker(
            name,
            account,
            "lists",
            step(json!({"items":[],"entries":entries})),
        )
        .await?;
        for n in 0..PLAYLISTS.len() {
            let tracks = (0..12)
                .map(|i| {
                    json!({"kind":"track","id":songs[(n*5+i*3)%songs.len()].1,
                "at":millis(self.at(self.day(70-i as i64*4),900)),"enc":null,"iv":null})
                })
                .collect::<Vec<_>>();
            self.worker(
                name,
                account,
                "page",
                step(json!({"items":[],"playlist":format!("demolist{n}"),
                "snapshot":"demo","offset":0,"entries":tracks,"done":"true"})),
            )
            .await?;
        }
        self.worker(
            name,
            account,
            "finish",
            step(json!({"full":"true","changed":0,"failed":0,"stats":{}})),
        )
        .await?;
        self.finish_import(account).await
    }

    async fn friends(&mut self) -> Result<()> {
        let user = self.user.clone();
        let mut random = self.random("friends");
        let own = self.notes.clone();
        for (f, friend) in FRIENDS.iter().enumerate() {
            let email = friend_email(&user, friend.handle);
            let username = format!(
                "{}-{}",
                friend.handle,
                &hex::encode(digest(&["friends", &user]))[..6]
            );
            let who =
                demo_people::create(&mut self.tx, &email, &username, friend.first, friend.last)
                    .await?;
            call!(
                self,
                &who,
                "kamille_api_change_friendship",
                "add",
                &user,
                None::<Uuid>,
                None::<&str>
            );
            call!(
                self,
                &user,
                "kamille_api_change_friendship",
                "accept",
                &who,
                None::<Uuid>,
                None::<&str>
            );
            for (n, &(ago, sport, title, note, minutes, meters)) in
                friend.activities.iter().enumerate()
            {
                let id = self.id(&format!("friend {f} activity {n}"));
                let begin = if ago == 0 {
                    400
                } else {
                    random.between(420, 1080)
                };
                if !self.past(self.day(ago), begin + minutes) {
                    continue;
                }
                let start = self.at(self.day(ago), begin);
                let end = start + TimeDelta::minutes(minutes);
                call!(
                    self,
                    &who,
                    "kamille_api_manual_activity",
                    id,
                    json!({"sport":sport,"visibility":"followers","title":title,"notes":(!note.is_empty()).then_some(note),
                        "startTime":iso(start),"endTime":iso(end),"durationSec":minutes*60,"distanceM":meters,
                        "elevationGainM":null,"caloriesKcal":null,"avgHr":null,"maxHr":null,"rpe":null})
                );
                self.notes.push((id, end));
                if n % 2 == f % 2 {
                    self.cheer(&user, id, end, false, 0, &mut random).await?;
                }
                if n == 2 {
                    let text = if f == 0 {
                        "Which way did you go up?"
                    } else {
                        "Eight! I would have stopped at four."
                    };
                    self.comment(&user, id, end + TimeDelta::minutes(95), text)
                        .await?;
                }
            }
            for &(index, ago, rating, review) in friend.films {
                self.watched(
                    (&who, friend.handle),
                    index,
                    ago,
                    rating,
                    review,
                    rating > 8,
                )
                .await?;
            }
            for &(index, ago, rating, review) in friend.books {
                self.book(
                    (&who, friend.handle),
                    index,
                    "read",
                    self.day(ago + 12),
                    Some(self.day(ago)),
                    json!({"rating":rating,"review":review}),
                )
                .await?;
            }
            for (n, &(id, end)) in own.iter().rev().take(26).enumerate() {
                if (n + f) % 3 != 2 {
                    self.cheer(&who, id, end, (n + f) % 4 == 0, n + f, &mut random)
                        .await?;
                }
            }
            // A like and a comment on a film of the account.
            let film = format!("watch-log:{}", self.id(&format!("film own {}", 11 - f * 4)));
            call!(
                self,
                &who,
                "kamille_api_feed_reaction",
                "like",
                &film,
                None::<Uuid>,
                None::<&str>
            );
            let text = if f == 0 {
                "Adding this to my list."
            } else {
                "The ending got me, too."
            };
            let said = call!(
                self,
                &who,
                "kamille_api_feed_reaction",
                "add_comment",
                &film,
                None::<Uuid>,
                text
            );
            // Written directly, because a comment is always written now.
            sqlx::query(
                "UPDATE public.feed_update_comments SET created_at=$2,updated_at=$2 WHERE id=$1",
            )
            .bind(uuid(&said["comment"]["id"])?)
            .bind(
                self.at(self.day(if f == 0 { 3 } else { 47 }), 560)
                    .min(self.now),
            )
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        }
        let maya: String = sqlx::query_scalar("SELECT id FROM public.\"user\" WHERE email=$1")
            .bind(friend_email(&user, FRIENDS[0].handle))
            .fetch_one(&mut *self.tx)
            .await
            .map_err(database)?;
        let foods = BTreeMap::new();
        let recipe = Recipe {
            name: FRIEND_RECIPE.0,
            about: FRIEND_RECIPE.1,
            minutes: (5, 0),
            servings: 1,
            lines: &[("oats", 60.0), ("yogurt", 120.0), ("berries", 60.0)],
            steps: &[
                "Stir everything together.",
                "Leave it in the fridge overnight.",
            ],
        };
        call!(
            self,
            &maya,
            "kamille_api_save_recipe",
            "create",
            None::<Uuid>,
            recipe_draft(&recipe, &foods, "followers")
        );
        Ok(())
    }

    async fn cheer(
        &mut self,
        who: &str,
        activity: Uuid,
        end: NaiveDateTime,
        say: bool,
        n: usize,
        random: &mut Random,
    ) -> Result<()> {
        call!(
            self,
            who,
            "kamille_api_write_like",
            activity,
            None::<Uuid>,
            true
        );
        if say {
            let at = end + TimeDelta::minutes(random.between(12, 220));
            self.comment(who, activity, at, CHEERS[n / 4 % CHEERS.len()])
                .await?;
        }
        Ok(())
    }
    async fn comment(
        &mut self,
        who: &str,
        activity: Uuid,
        at: NaiveDateTime,
        text: &str,
    ) -> Result<()> {
        let id = self.id(&format!("comment {who} {activity}"));
        call!(
            self,
            who,
            "kamille_api_write_comment",
            "create",
            activity,
            id,
            text,
            None::<&str>,
            None::<Uuid>,
            None::<&str>
        );
        // Written directly, because a comment is always written now.
        sqlx::query("UPDATE public.activity_comments SET created_at=$2,updated_at=$2 WHERE id=$1")
            .bind(id)
            .bind(at.min(self.now))
            .execute(&mut *self.tx)
            .await
            .map_err(database)?;
        Ok(())
    }

    /// Written directly, because the app can only count today as a day of the
    /// streak. An account that has earlier days keeps its own streak.
    async fn streak(&mut self) -> Result<()> {
        let added = sqlx::query_scalar::<_, NaiveDate>(
            "INSERT INTO public.streak_days(user_id,day)
               SELECT $1,d::date FROM generate_series($2::date-23,$2::date-1,interval '1 day') s(d)
                WHERE NOT EXISTS (SELECT FROM public.streak_days WHERE user_id=$1 AND day<$2) RETURNING day",
        )
        .bind(&self.user)
        .bind(self.today)
        .fetch_all(&mut *self.tx)
        .await
        .map_err(database)?;
        if let (Some(first), Some(last)) = (added.iter().min(), added.iter().max()) {
            self.note("demoStreak", json!([first, last])).await?;
        }
        Ok(())
    }
}

/// Written directly, because the functions stamp every row with the current
/// time. The feed, the recent foods and the friends page show or sort by these
/// stamps, so move them to when things would have happened.
async fn backdate(s: &mut Seeder) -> Result<()> {
    let (ids, stamps): (Vec<_>, Vec<_>) = std::mem::take(&mut s.notes).into_iter().unzip();
    sqlx::query(
        "WITH v AS (SELECT * FROM unnest($1::uuid[],$2::timestamp[]) v(id,at)),
           likes AS (UPDATE public.activity_likes l SET created_at=least(v.at+interval '40 minutes',timezone('utc',now()))
             FROM v WHERE l.activity_id=v.id)
         UPDATE public.activities a SET created_at=v.at,updated_at=v.at FROM v WHERE a.id=v.id",
    )
    .bind(ids)
    .bind(stamps)
    .execute(&mut *s.tx)
    .await
    .map_err(database)?;
    sqlx::query(&format!(
        "UPDATE public.nutrition_log_entries SET created_at=least(timezone('utc',now()),
            (local_date+make_interval(hours=>logged_hour)) AT TIME ZONE $2 AT TIME ZONE 'UTC')
          WHERE user_id=$1 AND id BETWEEN '{FIRST_ID}' AND '{LAST_ID}'"
    ))
    .bind(&s.user)
    .bind(&s.zone)
    .execute(&mut *s.tx)
    .await
    .map_err(database)?;
    let first = s.at(s.day(DAYS), 720);
    sqlx::query(
        "WITH friends AS (SELECT id FROM public.\"user\" WHERE email=ANY($3))
         UPDATE public.follows SET created_at=$2 WHERE (follower_id=$1 AND followed_id IN (SELECT id FROM friends))
            OR (followed_id=$1 AND follower_id IN (SELECT id FROM friends))",
    )
        .bind(&s.user)
        .bind(first)
        .bind(s.friend_emails())
        .execute(&mut *s.tx)
        .await
        .map_err(database)?;
    Ok(())
}

/// Plates come in steps of 1.25 kg.
fn weight(kg: f64) -> f64 {
    (kg / 1.25).round() * 1.25
}
fn set(kind: Option<&str>, kg: Option<f64>, reps: Option<i64>, seconds: Option<i64>) -> Value {
    json!({"setType":kind,"weightKg":kg.map(|w|format!("{w:.2}")),"reps":reps,"distanceM":null,"durationSec":seconds})
}
fn measure(name: &str, kind: &str, value: f64, unit: &str) -> Value {
    json!({"name":name,"kind":kind,"value":format!("{value:.2}"),"unit":unit})
}
fn next_month(day: NaiveDate) -> NaiveDate {
    day.with_day(1).unwrap() + chrono::Months::new(1)
}

/// Without a stored food, a line keeps the numbers it was written with.
fn recipe_draft(recipe: &Recipe, foods: &BTreeMap<&str, Uuid>, visibility: &str) -> Value {
    let lines = recipe
        .lines
        .iter()
        .map(|&(key, grams)| {
            let food = FOODS.iter().find(|f| f.key == key).expect("a demo food");
            let [kcal, protein, carbs, fat, fiber] = food.per100;
            json!({"text":format!("{grams} g {}",food.name.to_lowercase()),"amount":format!("{grams:.3}"),"amountMax":null,
                "name":food.name.to_lowercase(),"unit":"g","writtenGrams":null,
                "match":{"foodId":foods.get(key),"foodName":food.name,"foodSource":foods.get(key).map(|_|"custom"),
                    "per100g":{"caloriesKcal":kcal,"proteinG":protein,"carbsG":carbs,"fatG":fat,"fiberG":fiber},
                    "grams":grams,"gramsSource":"weight"}})
        })
        .collect::<Vec<_>>();
    json!({"name":recipe.name,"description":recipe.about,"sourceUrl":null,"prepMinutes":recipe.minutes.0,
        "cookMinutes":recipe.minutes.1,"servings":recipe.servings,"cookedWeightG":null,"steps":recipe.steps,
        "visibility":visibility,"ingredients":lines})
}
