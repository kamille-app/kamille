//! What goes into the archive. Each query reads only the account in `$1`, with
//! the reader login and the columns it may already read.
//!
//! A query returns `sort` (text), `id` (text) and `row` (an object). The pages
//! follow `sort`, then `id`. Deleted items are left out, and so is everything
//! that came from Strava.

pub(super) struct Table {
    /// Ends in `.csv` for one row per line, or `.json` for a list of objects.
    pub path: &'static str,
    pub about: &'static str,
    /// The order of the columns. Each is a key of `row`.
    pub columns: &'static [&'static str],
    pub sql: &'static str,
}

/// Times are UTC in the database.
macro_rules! utc {
    ($column:literal) => {
        concat!("to_char(", $column, ",'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')")
    };
}
/// Whether `a`, a row of activities, may be exported.
macro_rules! own_workout {
    () => {
        "a.user_id=$1 AND a.status='active' AND a.deleted_at IS NULL
         AND a.source<>'strava' AND a.provider_slug IS DISTINCT FROM 'strava'
         AND NOT EXISTS (SELECT FROM strava_activities s WHERE s.activity_id=a.id AND s.user_id=$1)"
    };
}

pub(super) const TABLES: &[Table] = &[
    Table {
        path: "account/settings.json",
        about: "Your units, time zone, profile texts and sharing settings.",
        columns: &[
            "time_zone",
            "weight_unit",
            "distance_unit",
            "elevation_unit",
            "bio",
            "location",
            "website",
            "profile_visibility",
            "recipes_visibility",
            "watching_visibility",
        ],
        sql: "SELECT '' AS sort,'' AS id,jsonb_build_object(
            'time_zone',p.preferences->>'timezone','weight_unit',p.fitness_weight_unit,
            'distance_unit',p.fitness_distance_unit,'elevation_unit',p.fitness_elevation_unit,
            'bio',s.bio,'location',s.location,'website',s.website,
            'profile_visibility',s.profile_visibility,'recipes_visibility',s.recipes_visibility,
            'watching_visibility',s.watching_visibility) AS row
          FROM (SELECT $1::text AS id) u
          LEFT JOIN user_preferences p ON p.user_id=u.id
          LEFT JOIN user_social_settings s ON s.user_id=u.id",
    },
    Table {
        path: "tasks/tasks.csv",
        about: "Your tasks, open and completed. Priority 4 is the most urgent.",
        columns: &[
            "id",
            "content",
            "description",
            "project",
            "section",
            "parent_task_id",
            "labels",
            "priority",
            "due_date",
            "due_time",
            "due_timezone",
            "repeats",
            "deadline_date",
            "duration",
            "duration_unit",
            "completed_at",
            "created_at",
            "updated_at",
        ],
        sql: concat!(
            "SELECT ",
            utc!("t.created_at"),
            " AS sort,t.id::text AS id,jsonb_build_object(
            'id',t.id,'content',t.content,'description',t.description,'project',p.name,'section',s.name,
            'parent_task_id',t.parent_task_id,'labels',array_to_string(t.labels,', '),'priority',t.priority,
            'due_date',t.due_date,'due_time',t.due_time,'due_timezone',t.due_timezone,
            'repeats',CASE WHEN t.due_is_recurring THEN t.due_string END,'deadline_date',t.deadline_date,
            'duration',t.duration_amount,'duration_unit',t.duration_unit,
            'completed_at',",
            utc!("t.completed_at"),
            ",'created_at',",
            utc!("t.created_at"),
            ",'updated_at',",
            utc!("t.updated_at"),
            ") AS row
          FROM tasks t LEFT JOIN task_projects p ON p.id=t.project_id AND p.user_id=t.user_id
          LEFT JOIN task_sections s ON s.id=t.section_id AND s.user_id=t.user_id
          WHERE t.user_id=$1 AND t.deleted_at IS NULL"
        ),
    },
    Table {
        path: "tasks/completions.csv",
        about: "Each time you completed a task. A repeating task has several.",
        columns: &["id", "task_id", "content", "due_date", "completed_at"],
        sql: concat!(
            "SELECT ",
            utc!("c.completed_at"),
            " AS sort,c.id::text AS id,jsonb_build_object(
            'id',c.id,'task_id',c.task_id,'content',c.content,'due_date',c.due_date,'completed_at',",
            utc!("c.completed_at"),
            ") AS row FROM task_completions c
          JOIN tasks t ON t.id=c.task_id AND t.user_id=c.user_id AND t.deleted_at IS NULL
          WHERE c.user_id=$1 AND c.undone_at IS NULL"
        ),
    },
    Table {
        path: "tasks/projects.json",
        about: "Your projects with their sections.",
        columns: &[
            "id",
            "name",
            "description",
            "color",
            "parent_project_id",
            "inbox",
            "favorite",
            "archived_at",
            "created_at",
            "sections",
        ],
        sql: concat!(
            "SELECT to_char(p.child_order,'S0000000000') AS sort,p.id::text AS id,jsonb_build_object(
            'id',p.id,'name',p.name,'description',p.description,'color',p.color,
            'parent_project_id',p.parent_project_id,'inbox',p.is_inbox,'favorite',p.is_favorite,
            'archived_at',",
            utc!("p.archived_at"),
            ",'created_at',",
            utc!("p.created_at"),
            ",'sections',coalesce((SELECT jsonb_agg(jsonb_build_object(
                'id',s.id,'name',s.name,'description',s.description) ORDER BY s.section_order,s.id)
              FROM task_sections s WHERE s.project_id=p.id AND s.user_id=$1 AND s.deleted_at IS NULL),'[]')
            ) AS row FROM task_projects p WHERE p.user_id=$1 AND p.deleted_at IS NULL"
        ),
    },
    Table {
        path: "tasks/labels.json",
        about: "Your labels.",
        columns: &["id", "name", "color", "favorite"],
        sql: "SELECT name AS sort,id::text AS id,jsonb_build_object(
            'id',id,'name',name,'color',color,'favorite',is_favorite) AS row
          FROM task_labels WHERE user_id=$1 AND deleted_at IS NULL",
    },
    Table {
        path: "tasks/filters.json",
        about: "Your saved filters.",
        columns: &["id", "name", "query", "color", "favorite"],
        sql: "SELECT name AS sort,id::text AS id,jsonb_build_object(
            'id',id,'name',name,'query',query,'color',color,'favorite',is_favorite) AS row
          FROM task_filters WHERE user_id=$1 AND deleted_at IS NULL",
    },
    Table {
        path: "food/log.csv",
        about: "What you ate and drank. The nutrients are for the whole entry.",
        columns: &[
            "id",
            "date",
            "time",
            "food",
            "brand",
            "quantity",
            "serving",
            "grams",
            "volume_ml",
            "calories_kcal",
            "protein_g",
            "carbs_g",
            "fat_g",
            "fiber_g",
            "kind",
        ],
        sql: "SELECT to_char(local_date,'YYYY-MM-DD')||to_char(logged_hour*100+logged_minute,'0000') AS sort,
            id::text AS id,jsonb_build_object(
            'id',id,'date',local_date,'time',to_char(make_time(logged_hour,logged_minute,0),'HH24:MI'),
            'food',food_name,'brand',brand,'quantity',serving_quantity,'serving',serving_label,
            'grams',gram_weight,'volume_ml',volume_ml,'calories_kcal',calories_kcal,'protein_g',protein_g,
            'carbs_g',carbs_g,'fat_g',fat_g,'fiber_g',fiber_g,'kind',entry_kind) AS row
          FROM nutrition_log_entries WHERE user_id=$1 AND deleted_at IS NULL",
    },
    Table {
        path: "food/water.csv",
        about: "The water you logged.",
        columns: &["id", "date", "time", "volume_ml"],
        sql: "SELECT to_char(local_date,'YYYY-MM-DD')||to_char(logged_hour*100+logged_minute,'0000') AS sort,
            id::text AS id,jsonb_build_object(
            'id',id,'date',local_date,'time',to_char(make_time(logged_hour,logged_minute,0),'HH24:MI'),
            'volume_ml',volume_ml) AS row
          FROM nutrition_water_logs WHERE user_id=$1 AND deleted_at IS NULL",
    },
    Table {
        path: "food/days.csv",
        about: "Your notes about a day, and whether you marked it as complete.",
        columns: &["date", "status", "notes"],
        sql: "SELECT to_char(local_date,'YYYY-MM-DD') AS sort,'' AS id,jsonb_build_object(
            'date',local_date,'status',status,'notes',notes) AS row
          FROM nutrition_days WHERE user_id=$1",
    },
    Table {
        path: "food/goals.json",
        about: "Your weight goals.",
        columns: &[
            "id",
            "type",
            "target_weight_kg",
            "target_rate_pct_per_week",
            "started_on",
            "ended_on",
            "active",
        ],
        sql: "SELECT coalesce(to_char(started_on,'YYYY-MM-DD'),'') AS sort,id::text AS id,jsonb_build_object(
            'id',id,'type',goal_type,'target_weight_kg',target_weight_kg,
            'target_rate_pct_per_week',target_rate_pct_per_week,'started_on',started_on,'ended_on',ended_on,
            'active',is_active) AS row
          FROM nutrition_goals WHERE user_id=$1",
    },
    Table {
        path: "food/profile.json",
        about: "What you entered for your calorie targets.",
        columns: &["sex", "birth_year", "height_cm", "activity_level"],
        sql: "SELECT '' AS sort,'' AS id,jsonb_build_object(
            'sex',sex,'birth_year',birth_year,'height_cm',height_cm,'activity_level',activity_level) AS row
          FROM nutrition_profiles WHERE user_id=$1",
    },
    Table {
        path: "fitness/workouts.csv",
        about: "Your workouts and activities. `route` is an encoded polyline, as map programs use it.",
        columns: &[
            "id",
            "started_at",
            "ended_at",
            "sport",
            "title",
            "source",
            "service",
            "duration_sec",
            "distance_m",
            "elevation_gain_m",
            "calories_kcal",
            "average_heart_rate",
            "maximum_heart_rate",
            "effort",
            "visibility",
            "notes",
            "route",
        ],
        sql: concat!(
            "SELECT ",
            utc!("coalesce(a.start_time,a.created_at)"),
            " AS sort,a.id::text AS id,jsonb_build_object('id',a.id,'started_at',",
            utc!("a.start_time"),
            ",'ended_at',",
            utc!("a.end_time"),
            ",'sport',a.sport,'title',a.title,'source',a.source,'service',a.provider_slug,
            'duration_sec',a.duration_sec,'distance_m',a.distance_m,'elevation_gain_m',a.elevation_gain_m,
            'calories_kcal',a.calories_kcal,'average_heart_rate',a.avg_hr,'maximum_heart_rate',a.max_hr,
            'effort',a.rpe,'visibility',a.visibility,'notes',a.notes,'route',a.route_polyline) AS row
          FROM activities a WHERE ",
            own_workout!()
        ),
    },
    Table {
        path: "fitness/sets.csv",
        about: "The sets of your workouts, in order. `workout_id` is the `id` in workouts.csv.",
        columns: &[
            "workout_id",
            "position",
            "exercise",
            "type",
            "reps",
            "weight_kg",
            "duration_sec",
            "distance_m",
            "notes",
        ],
        sql: concat!(
            "SELECT ",
            utc!("coalesce(a.start_time,a.created_at)"),
            "||a.id||to_char(x.order_index,'S0000000000') AS sort,x.id::text AS id,jsonb_build_object(
            'workout_id',a.id,'position',x.order_index+1,'exercise',x.exercise_name,'type',x.set_type,
            'reps',x.reps,'weight_kg',x.weight_kg,'duration_sec',x.duration_sec,'distance_m',x.distance_m,
            'notes',x.notes) AS row
          FROM activities a JOIN activity_sets x ON x.activity_id=a.id WHERE ",
            own_workout!()
        ),
    },
    Table {
        path: "fitness/measurements.csv",
        about: "Your body measurements. Several can share one check-in. A check-in with only a note has no value.",
        columns: &[
            "check_in_id",
            "recorded_at",
            "name",
            "kind",
            "value",
            "unit",
            "service",
            "notes",
        ],
        sql: concat!(
            "SELECT ",
            utc!("e.recorded_at"),
            "||e.id AS sort,coalesce(m.id::text,'') AS id,jsonb_build_object('check_in_id',e.id,'recorded_at',",
            utc!("e.recorded_at"),
            ",'name',m.name,'kind',m.kind,'value',m.value,'unit',m.unit,'service',e.provider_slug,
            'notes',e.notes) AS row
          FROM fitness_progress_entries e LEFT JOIN fitness_progress_measurements m ON m.entry_id=e.id
          WHERE e.user_id=$1 AND e.deleted_at IS NULL"
        ),
    },
];

/// Photos of one area. `row` has the file's ID in `file_id` and the date for its
/// name in `day`. The other keys go into a list next to the photos.
pub(super) struct Photos {
    pub folder: &'static str,
    pub list: &'static str,
    pub about: &'static str,
    pub columns: &'static [&'static str],
    pub sql: &'static str,
}

/// Whether `f`, a row of storage_files, belongs to the account and is there.
macro_rules! own_file {
    () => {
        "f.user_id=$1 AND f.deleted_at IS NULL AND f.status NOT IN ('pending','failed')"
    };
}

pub(super) const PHOTOS: &[Photos] = &[
    Photos {
        folder: "food/photos",
        list: "food/photos.csv",
        about: "Your meal photos. `entry_ids` are the entries in log.csv that a photo belongs to.",
        columns: &["file", "entry_ids", "added_at"],
        sql: concat!(
            "SELECT ",
            utc!("p.created_at"),
            " AS sort,p.id::text AS id,jsonb_build_object('file_id',p.file_id,'bytes',f.size_bytes,
            'day',to_char(p.created_at,'YYYY-MM-DD'),'added_at',",
            utc!("p.created_at"),
            ",'entry_ids',string_agg(e.id::text,' ' ORDER BY e.id)) AS row
          FROM nutrition_meal_photos p JOIN storage_files f ON f.id=p.file_id
          JOIN nutrition_meal_photo_entries l ON l.photo_id=p.id
          JOIN nutrition_log_entries e ON e.id=l.entry_id AND e.user_id=$1 AND e.deleted_at IS NULL
          WHERE p.user_id=$1 AND ",
            own_file!(),
            " GROUP BY p.id,f.id"
        ),
    },
    Photos {
        folder: "fitness/photos",
        list: "fitness/photos.csv",
        about: "Your progress photos, exactly as you uploaded them. They can contain the place where they were taken. \
                `check_in_id` is the one in measurements.csv.",
        columns: &["file", "check_in_id", "recorded_at"],
        sql: concat!(
            "SELECT ",
            utc!("e.recorded_at"),
            " AS sort,p.id::text AS id,jsonb_build_object('file_id',p.file_id,'bytes',f.size_bytes,
            'day',to_char(e.recorded_at,'YYYY-MM-DD'),'check_in_id',e.id,'recorded_at',",
            utc!("e.recorded_at"),
            ") AS row
          FROM fitness_progress_photos p JOIN fitness_progress_entries e ON e.id=p.entry_id
          JOIN storage_files f ON f.id=p.file_id
          WHERE e.user_id=$1 AND e.deleted_at IS NULL AND ",
            own_file!()
        ),
    },
];
