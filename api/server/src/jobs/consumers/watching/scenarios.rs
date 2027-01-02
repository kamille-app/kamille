//! What happens to films and shows, one thing after another. `watching.sql` has the functions.
//! Films have the numbers below 2000.
use super::{Work::*, *};

const DUE: &str = "SELECT watching_test.due()";

fn fails(_: &Ask) -> Reply {
    Status(500)
}
/// By the last figures of the title, in the scenarios that have one of each.
fn mixed(ask: &Ask) -> Reply {
    match ask.what {
        "movie/1003" | "movie/1004" | "tv/2001/season/2" => Status(500),
        "movie/1005" | "tv/2001/season/3" | "tv/2002/season/1" => Status(404),
        "movie/1006" => But(json!({"id":1})),
        "movie/1007" => But(json!({"adult":true})),
        "movie/1008" => Status(302),
        "movie/1009" => Text("not JSON"),
        "tv/2003/season/1" => But(json!({"season_number":9})),
        _ => Found,
    }
}
fn refusals(ask: &Ask) -> Reply {
    match ask.step {
        0 => Status(401),
        1 => Limit(429, "7200"),
        2 => Limit(429, "Fri, 01 Jan 2100 00:00:00 GMT"),
        3 => Limit(429, "7"),
        4 => Limit(503, "900"),
        _ => Status(403),
    }
}

/// Something for both halves of a night: an import of films and one of books that stopped, and
/// titles that are old.
const TWO_HALVES: &str = "SELECT watching_test.title(1001,181), watching_test.title(1002,181), watching_test.title(1003,160), watching_test.has('me',1003);
    SELECT watching_test.imports(1,'me','matching',40);
    UPDATE public.watching_import_films SET title_id=watching_test.id('fa',1001);
    INSERT INTO public.reading_imports(user_id,source,status,rows,progress,created_at,updated_at)
     VALUES('me','goodreads','running','[]','{}',watching_test.ago(0.1),watching_test.ago(0.1))";

/// The jobs that the clock starts.
pub(super) const QUEUE: &[Scenario] = &[
    Scenario {
        name: "the catalogue has nothing to do",
        setup: "SELECT watching_test.title(1001,1); SELECT watching_test.title(1002,170,true,'{\"blanked_at\":\"2026-01-01\"}'); SELECT watching_test.seed('book','9780000000000',1)",
        steps: &[step(Warm, "")],
        says: plain,
    },
    Scenario {
        name: "no turn of the catalogue before its time or beyond the amount of a day",
        setup: "SELECT watching_test.title(1001,1,false), watching_test.turn(0);
            UPDATE public.media_catalog_progress SET next_at=watching_test.ago(-0.25)",
        steps: &[
            step(Warm, ""),
            step(Warm, "SELECT watching_test.turn(0,72)"),
            step(
                Warm,
                "UPDATE public.media_catalog_progress SET day=day-1,status='started'",
            ),
        ],
        says: plain,
    },
    Scenario {
        // First what is on a shelf or in an import, then what many want, then the oldest.
        name: "the catalogue renews what is old",
        setup: "SELECT watching_test.title(n,d) FROM (VALUES(1001,155),(1002,160),(1003,170),(1004,151),(2001,152),(1005,149)) t(n,d);
            SELECT watching_test.title(1006,175,true,jsonb_build_object('refresh_attempted_at',watching_test.ago(0.9)));
            SELECT watching_test.has('me',1001), watching_test.seed('movie','1002',5), watching_test.seed('movie','1003',-1);
            SELECT watching_test.imports(1,'me','done',60);
            UPDATE public.watching_import_films SET title_id=watching_test.id('fa',1004);
            SELECT watching_test.credit(1001,9003,155), watching_test.season(2001,1,152), watching_test.season(2001,5,152)",
        steps: &[
            step(Warm, ""),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
        ],
        says: plain,
    },
    Scenario {
        name: "the catalogue completes what is not",
        setup: "SELECT watching_test.title(1001,3,false), watching_test.title(1002,2,false), watching_test.title(2001,4,false);
            SELECT watching_test.title(1003,5,true,'{\"movie_credits_at\":null}')",
        steps: &[
            step(Warm, ""),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
        ],
        says: plain,
    },
    Scenario {
        // Those that are here already or have no right number are done without a question.
        name: "the catalogue finds what many want",
        setup: "SELECT watching_test.title(1001,1);
            SELECT watching_test.seed(k,x,p,d) FROM (VALUES('movie','1001',9,0),('movie','0100',8,0),('movie','9999999999',7,0),
             ('movie','1002',6,149),('movie','1003',5,0),('movie','1004',9,151),('tv','2001',2,0),('tv','2002',3,0)) s(k,x,p,d)",
        steps: &[
            step(Warm, ""),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
        ],
        says: plain,
    },
    Scenario {
        // Only every eighth turn is for something else while something is old.
        name: "the turns of the catalogue",
        setup: "SELECT watching_test.title(n,160) FROM generate_series(1001,1009) n;
            SELECT watching_test.title(1011,3,false), watching_test.title(1012,3,false), watching_test.title(1013,3,true,'{\"movie_credits_at\":null}');
            SELECT watching_test.seed('movie','1021',1), watching_test.seed('movie','1022',-1), watching_test.seed('tv','2021',1), watching_test.seed('tv','2022',-1)",
        steps: &[
            step(Warm, "SELECT watching_test.turn(6)"),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, "SELECT watching_test.turn(15)"),
            step(Warm, "SELECT watching_test.turn(23)"),
            step(Warm, "SELECT watching_test.turn(31)"),
            step(Warm, "SELECT watching_test.turn(111)"),
        ],
        says: plain,
    },
    Scenario {
        // A try that failed goes behind the others, and only one in four turns is for those.
        name: "a new film fails three times",
        setup: "SELECT watching_test.seed('movie','1001',5), watching_test.seed('movie','1002',1), watching_test.turn(1)",
        steps: &[
            step(Warm, ""),
            step(Warm, "SELECT watching_test.turn(13)"),
            step(Warm, "SELECT watching_test.turn(13)"),
            step(Warm, DUE),
        ],
        says: |ask| {
            if ask.what == "movie/1001" {
                Status(500)
            } else {
                Found
            }
        },
    },
    Scenario {
        name: "the catalogue gets no title",
        setup: "SELECT watching_test.seed('movie',n::text,1100-n) FROM generate_series(1003,1009) n",
        steps: &[
            step(Warm, "SELECT watching_test.turn(1)"),
            step(
                Warm,
                "DELETE FROM public.media_catalog_seeds WHERE external_id='1003'; SELECT watching_test.turn(1)",
            ),
            step(
                Warm,
                "DELETE FROM public.media_catalog_seeds WHERE external_id='1004'; SELECT watching_test.turn(1)",
            ),
            step(Warm, "SELECT watching_test.turn(1)"),
            step(
                Warm,
                "DELETE FROM public.media_catalog_seeds WHERE external_id='1006'; SELECT watching_test.turn(1)",
            ),
            step(Warm, "SELECT watching_test.turn(1)"),
            step(
                Warm,
                "DELETE FROM public.media_catalog_seeds WHERE external_id='1008'; SELECT watching_test.turn(1)",
            ),
        ],
        says: mixed,
    },
    Scenario {
        // A title that is gone at TMDB keeps its name here, and so does one that nobody could
        // ask about for 180 days.
        name: "an old title is gone, or cannot be renewed",
        setup: "SELECT watching_test.title(1005,160), watching_test.title(1004,181), watching_test.title(1003,170);
            SELECT watching_test.has('me',1003,1004,1005);
            SELECT watching_test.credit(1005,9003,160,10), watching_test.credit(1004,9004,181,10), watching_test.credit(1003,9005,170,10)",
        steps: &[step(Warm, ""), step(Warm, DUE), step(Warm, DUE)],
        says: mixed,
    },
    Scenario {
        name: "TMDB wants a pause from the catalogue",
        setup: "SELECT watching_test.seed('movie','1001',5)",
        steps: &[
            step(Warm, ""),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(Warm, DUE),
            step(
                Warm,
                "SELECT watching_test.due(), watching_test.title(1002,181), watching_test.has('me',1002)",
            ),
        ],
        says: refusals,
    },
    Scenario {
        name: "another worker has the turn",
        setup: "SELECT watching_test.seed('movie','1001',5)",
        steps: &[
            Step {
                work: Warm,
                before: "",
                during: "SELECT pg_advisory_xact_lock(hashtextextended('catalog-work:tmdb',0))",
            },
            step(Warm, ""),
        ],
        says: plain,
    },
    Scenario {
        name: "an answer for the catalogue comes too late",
        setup: "SELECT watching_test.title(1001,170), watching_test.title(1002,160)",
        steps: &[step(Warm, ""), step(Warm, DUE), step(Warm, DUE)],
        says: |ask| match ask.step {
            0 => Meanwhile("UPDATE public.media_catalog_progress SET turn=turn+1"),
            1 => Meanwhile(
                "UPDATE public.screen_titles SET title='Newer',fetched_at=watching_test.ago(0) WHERE tmdb_id=1001",
            ),
            _ => Meanwhile("DELETE FROM public.screen_titles WHERE tmdb_id=1002"),
        },
    },
    Scenario {
        name: "a night without anything",
        setup: "SELECT watching_test.title(1001,1), watching_test.has('me',1001)",
        steps: &[step(Nightly, "")],
        says: plain,
    },
    Scenario {
        name: "imports that stopped or that nobody confirmed",
        setup: r#"SELECT watching_test.imports(1,'me','matching',40), watching_test.imports(2,'quiet','running',40), watching_test.imports(3,'other','running',40,'{"summary":{"added":3,"error":"Its own"}}');
            SELECT watching_test.imports(4,'busy','running',100,jsonb_build_object('progressed_at',watching_test.ago(0.01)));
            SELECT watching_test.imports(5,'slow','preview',8*1440), watching_test.imports(6,'me','done',6*1440), watching_test.imports(7,'me','failed',8*1440), watching_test.imports(8,'new','preview',6*1440);
            INSERT INTO public.reading_imports(user_id,source,status,rows,progress,created_at,updated_at) VALUES
             ('me','goodreads','running','[]','{"total":9,"imported":2}',watching_test.ago(0.1),watching_test.ago(0.1)),
             ('other','goodreads','preview','[]','{}',watching_test.ago(2),watching_test.ago(2)),
             ('other','storygraph','preview','[]','{}',watching_test.ago(0.1),watching_test.ago(0.1))"#,
        steps: &[step(Nightly, ""), step(Nightly, "")],
        says: plain,
    },
    Scenario {
        // One old title is only in an import that stopped. It goes in the night in which the
        // import ends, so the imports come first. While their end cannot be saved, that of a
        // film or that of a book, nothing else happens in the night either.
        name: "the end of an import cannot be saved",
        setup: TWO_HALVES,
        steps: &[
            step(Nightly, "SELECT watching_test.breaks('watching_imports')"),
            step(Nightly, "SELECT watching_test.breaks('reading_imports')"),
            step(Nightly, "SELECT watching_test.breaks(NULL)"),
        ],
        says: plain,
    },
    Scenario {
        // The imports have ended all the same, and nobody hears of it twice.
        name: "the imports end, and the titles cannot be looked through",
        setup: TWO_HALVES,
        steps: &[
            step(Nightly, "SELECT watching_test.breaks('screen_titles')"),
            step(Nightly, "SELECT watching_test.breaks(NULL)"),
        ],
        says: plain,
    },
    Scenario {
        name: "old titles that nobody has",
        setup: "SELECT watching_test.title(1001,181), watching_test.title(1002,179), watching_test.title(1003,181), watching_test.title(2001,20), watching_test.title(2002,20);
            SELECT watching_test.imports(1,'me','done',60); UPDATE public.watching_import_films SET title_id=watching_test.id('fa',1003);
            SELECT watching_test.credit(1001,9001,20,10), watching_test.credit(1002,9002,181), watching_test.credit(1002,9003,179,10);
            SELECT watching_test.season(2001,1,20,181), watching_test.season(2001,2,20,179), watching_test.season(2002,1,20,181), watching_test.has('me',2002);
            SELECT watching_test.seed('movie','1001',1,151), watching_test.seed('tv','2001',1,149), watching_test.seed('book','9780000000000',1,300);
            INSERT INTO public.muse_watch_requests(user_id,client_request_id,tool,request_hash,result,created_at)
             VALUES('me','old','t','h','{}',watching_test.ago(31)),('me','new','t','h','{}',watching_test.ago(29))",
        steps: &[step(Nightly, "")],
        says: plain,
    },
    Scenario {
        // The third season of 2001 is gone for long, so nobody asks for the fourth one.
        name: "the titles on a shelf that are old",
        setup: "SELECT watching_test.title(1001,160), watching_test.title(1002,3,false), watching_test.title(1003,159), watching_test.title(1004,181), watching_test.title(1005,158), watching_test.title(1006,157);
            SELECT watching_test.title(2001,156), watching_test.title(2002,20), watching_test.title(2003,20), watching_test.title(2004,20), watching_test.title(1007,149);
            SELECT watching_test.season(2001,1,160,160), watching_test.season(2001,2,160,160), watching_test.season(2001,3,190,190), watching_test.season(2001,4,190,190);
            SELECT watching_test.season(2002,1,20,160), watching_test.season(2003,1,20,160), watching_test.season(2004,0,160), watching_test.season(2004,1,20,20);
            SELECT watching_test.credit(1001,9003,160), watching_test.credit(1005,9004,158,5);
            SELECT watching_test.has('me',1001,1002,1003,1004,1005,1006,1007,2001,2002,2003,2004), watching_test.has('other',1001)",
        steps: &[step(Nightly, ""), step(Nightly, "")],
        says: mixed,
    },
    Scenario {
        // TMDB is not asked for anything else in that night, not even for its settings.
        name: "TMDB wants a pause in the night",
        setup: "SELECT watching_test.title(1001,160), watching_test.title(1002,159), watching_test.has('me',1001,1002)",
        steps: &[
            step(Nightly, ""),
            step(
                Nightly,
                "DELETE FROM public.watch_entries; DELETE FROM public.screen_titles; SELECT watching_test.title(2001,20), watching_test.title(1002,155,true,jsonb_build_object('refresh_attempted_at',watching_test.ago(1)));
                 SELECT watching_test.season(2001,1,160,160), watching_test.season(2001,2,160,160), watching_test.has('me',2001,1002)",
            ),
        ],
        says: |_| Limit(429, "7"),
    },
    Scenario {
        name: "the titles change while TMDB answers",
        setup: "SELECT watching_test.title(1001,160), watching_test.title(1002,159), watching_test.has('me',1001,1002);
            SELECT watching_test.title(2001,20), watching_test.season(2001,1,160,160), watching_test.has('me',2001)",
        steps: &[step(Nightly, "")],
        says: |ask| match ask.what {
            "movie/1001" => Meanwhile(
                "DELETE FROM public.watch_entries WHERE title_id=watching_test.id('fa',1001)",
            ),
            "movie/1002" => Meanwhile(
                "UPDATE public.screen_titles SET title='Newer',fetched_at=watching_test.ago(0) WHERE tmdb_id=1002",
            ),
            "tv/2001/season/1" => Meanwhile(
                "UPDATE public.screen_seasons SET name='Newer',fetched_at=watching_test.ago(0)",
            ),
            _ => Found,
        },
    },
    Scenario {
        name: "the settings of TMDB for pictures",
        setup: "",
        steps: &[
            step(Nightly, ""),
            step(Nightly, ""),
            step(Nightly, ""),
            step(Nightly, ""),
            step(Nightly, ""),
            step(Nightly, ""),
        ],
        says: |ask| {
            let images = |base: &str, posters: Value| {
                But(
                    json!({"images":{"secure_base_url":base,"poster_sizes":posters,"backdrop_sizes":["w1",""]}}),
                )
            };
            match ask.step {
                0 => images("https://images.example.test/t/p/", json!(["w5"])),
                1 => images("https://image.tmdb.org/t/p/", Value::Null),
                2 => Status(500),
                3 => images("https://image.tmdb.org/t/p", json!(["w5", "", 7])),
                4 => Meanwhile(
                    "UPDATE public.tmdb_configuration SET secure_base_url='newer',fetched_at=watching_test.ago(-0.01)",
                ),
                _ => Text("not JSON"),
            }
        },
    },
];

/// What the loop does with the jobs that the website leaves.
pub(super) const LOOP: &[Scenario] = &[
    Scenario {
        name: "the sizes of pictures",
        setup: "",
        steps: &[
            step(Loop, "SELECT watching_test.images(1,29)"),
            step(Loop, "SELECT watching_test.images(1,31)"),
            step(Loop, "SELECT watching_test.images(1,NULL)"),
        ],
        says: plain,
    },
    Scenario {
        // A show that goes on is old after a day, and another one after 30. Of its seasons only
        // the last is asked for again.
        name: "the shows of a shelf",
        setup: r#"SELECT watching_test.title(2001,20), watching_test.title(2002,31), watching_test.title(2003,2,true,'{"tv_status":"Returning Series"}'), watching_test.title(2004,2,false);
            SELECT watching_test.title(2005,2,false,jsonb_build_object('refresh_attempted_at',watching_test.ago(0))), watching_test.title(2006,2,false), watching_test.title(1001,31);
            SELECT watching_test.season(2001,0,20), watching_test.season(2001,1,20,20), watching_test.season(2001,2,20);
            SELECT watching_test.season(2002,1,40,40), watching_test.season(2002,2,40,40), watching_test.season(2003,1,2,2), watching_test.season(2003,2,2,2);
            SELECT watching_test.has('me',2001,2002,2003,2004,2005,1001), watching_test.has('other',2006);
            SELECT watching_test.shows(1,'me',2001,2002,2003,2004,2005,2006,1001)"#,
        steps: &[
            step(Loop, ""),
            step(Loop, "SELECT watching_test.shows(1,'me',2001,2002)"),
        ],
        says: plain,
    },
    Scenario {
        name: "the oldest job comes first, and one may be empty",
        setup: "SELECT watching_test.title(1001,31), watching_test.title(1002,31), watching_test.has('me',1002), watching_test.has('other',1001);
            SELECT watching_test.shows(2,'me',1002), watching_test.shows(1,'other',1001), watching_test.shows(3,'me',1002);
            UPDATE public.kamille_api_media_jobs SET payload='{\"titleIds\":[]}' WHERE id=watching_test.id('fd',3);
            INSERT INTO public.kamille_api_media_jobs(id,user_id,action,payload,available_at) VALUES(watching_test.id('fd',4),'me','refresh-shows','{\"titleIds\":[\"no title\"]}',now()+interval '1 day 4 seconds')",
        steps: &[step(Loop, "")],
        says: plain,
    },
    Scenario {
        // The loop goes on with the next title. Only a pause would stop it.
        // As in the night, nobody asks for the season after one that is gone for long.
        name: "TMDB has no answer for the loop",
        setup: "SELECT watching_test.title(1003,31), watching_test.title(1005,31), watching_test.title(1004,181), watching_test.title(1006,31);
            SELECT watching_test.title(2001,2), watching_test.title(2002,2), watching_test.title(2003,2);
            SELECT watching_test.season(2001,1,2), watching_test.season(2001,2,2), watching_test.season(2001,3,190), watching_test.season(2001,4,2), watching_test.season(2002,1,2), watching_test.season(2003,1,2);
            SELECT watching_test.has('me',1003,1004,1005,1006,2001,2002,2003), watching_test.shows(1,'me',1003,1005,1004,1006,2001,2002,2003)",
        steps: &[step(Loop, "")],
        says: mixed,
    },
    Scenario {
        // The job stays for two minutes. Then it is taken again, and a title only when it was
        // not tried within a minute.
        name: "TMDB wants a pause from the loop",
        setup: "SELECT watching_test.title(1001,31), watching_test.title(1002,31), watching_test.has('me',1001,1002), watching_test.shows(1,'me',1001,1002)",
        steps: &[
            step(Loop, ""),
            step(
                Loop,
                "SELECT watching_test.again();
                 UPDATE public.screen_titles SET refresh_attempted_at=refresh_attempted_at-interval '2 minutes'",
            ),
        ],
        says: |ask| {
            if ask.step == 0 {
                Limit(429, "7")
            } else {
                Found
            }
        },
    },
    Scenario {
        name: "TMDB does not say its settings",
        setup: "SELECT watching_test.images(1,31)",
        steps: &[step(Loop, "")],
        says: fails,
    },
    Scenario {
        name: "another worker has the job",
        setup: "SELECT watching_test.title(1001,31), watching_test.has('me',1001), watching_test.shows(1,'me',1001)",
        steps: &[
            // It is just taking it. Its lock lets `go` pass, and not the loop.
            Step {
                work: Loop,
                before: "",
                during: "SELECT FROM public.kamille_api_media_jobs FOR KEY SHARE",
            },
            // And works on it.
            step(
                Loop,
                "UPDATE public.kamille_api_media_jobs SET lease=gen_random_uuid(),available_at=now()+interval '2 minutes'",
            ),
        ],
        says: plain,
    },
    Scenario {
        // It took longer than two minutes, and another worker has the job now.
        name: "the loop loses its job",
        setup: "SELECT watching_test.title(1001,31), watching_test.title(1002,31), watching_test.has('me',1001,1002), watching_test.shows(1,'me',1001,1002)",
        steps: &[step(Loop, "")],
        says: |_| {
            Meanwhile("UPDATE public.kamille_api_media_jobs SET lease=gen_random_uuid()")
        },
    },
];

/// A computer without a key asks nothing, and what is too old goes away all the same.
pub(super) const WITHOUT_KEY: &[Scenario] = &[Scenario {
    name: "nothing is asked without a key",
    setup: "SELECT watching_test.title(1001,160), watching_test.title(1002,181), watching_test.title(1003,3,false), watching_test.title(2001,156), watching_test.title(1004,181);
        SELECT watching_test.season(2001,1,190,190), watching_test.has('me',1001,1002,1003,2001), watching_test.seed('movie','1009',1), watching_test.imports(1,'me','running',40)",
    steps: &[
        step(Warm, ""),
        step(Nightly, ""),
        step(
            Loop,
            "UPDATE public.screen_titles SET refresh_attempted_at=NULL,blanked_at=NULL; SELECT watching_test.images(1,31), watching_test.shows(2,'me',1001,1002,2001)",
        ),
    ],
    says: plain,
}];
