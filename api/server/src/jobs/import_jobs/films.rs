//! Exports of Letterboxd. TMDB finds their films.
use super::{
    Again, Ask, Broken, Data, HandOver, Last, Meanwhile, Next, NoPush, NoQueue, Odd, Reply,
    Situation, Status, Twice,
};
use serde_json::{Value, json};

/// An export waits to be matched. The situation says which films it has.
const MATCH: &str = "
 INSERT INTO watching_imports(id,user_id,status,counts,status_entered_at,created_at,updated_at)
  VALUES('#e1','me','matching','{\"ignoredFiles\":1,\"unreadableRows\":2,\"unusedReviews\":3,\"truncatedReviews\":4}','@-5m','@-5m','@-5m');
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f1','me','letterboxd-match','#e1','@-5m');";
/// The person said yes to what was found.
const CONFIRM: &str =
    "UPDATE watching_imports SET status='running',confirm_generation=1 WHERE id='#e1';
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,generation,available_at) VALUES('#f2','me','letterboxd-import','#e1',1,'@-1m')";
/// Three films that TMDB is asked for.
const THREE: &str = "INSERT INTO watching_import_films(id,import_id,key,position,payload)
  SELECT ('70000000-0000-4000-8000-00000000000'||n)::uuid,'#e1','film '||n,n,
   jsonb_build_object('name','Film '||n,'year',2000,'watchlist',true,'watchedOnly',false,'liked',false,'logs','[]'::jsonb)
  FROM generate_series(1,3) n";
/// An import that runs, with two films that were found.
const FOUND: &str = "
 INSERT INTO screen_titles(id,kind,tmdb_id,title,year,fetched_at,created_at,updated_at) VALUES
  ('#b1','movie',11,'First',2000,'@-9d','@-9d','@-9d'),('#b2','movie',12,'Second',2000,'@-9d','@-9d','@-9d');
 INSERT INTO watching_imports(id,user_id,status,counts,confirm_generation,status_entered_at,created_at,updated_at)
  VALUES('#e1','me','running','{}',1,'@-5m','@-5m','@-5m');
 INSERT INTO watching_import_films(id,import_id,key,position,payload,decision,title_id,match_state) VALUES
  ('#71','#e1','first',1,'{\"name\":\"First\",\"watchedOnly\":true,\"liked\":false,\"logs\":[]}','matched','#b1','done'),
  ('#72','#e1','second',2,'{\"name\":\"Second\",\"watchedOnly\":false,\"watchlist\":true,\"liked\":false,\"logs\":[]}','matched','#b2','done');
 INSERT INTO kamille_import_dispatch(id,actor,job,ref,generation,available_at) VALUES('#f2','me','letterboxd-import','#e1',1,'@-1m');";

fn film(id: i64, title: &str, released: &str) -> Value {
    json!({"id":id,"title":title,"original_title":title,"release_date":released})
}
fn show(id: i64, title: &str, released: &str) -> Value {
    json!({"id":id,"name":title,"original_name":title,"first_air_date":released})
}
fn answer(ask: &Ask) -> Option<Reply> {
    let results = match (ask.what, ask.with["query"].as_str()?) {
        ("search/movie", "One") => vec![
            json!({"id":101,"title":"One","original_title":"Eins","release_date":"2001-02-03",
                "overview":"About one.","original_language":"de","poster_path":"/one.jpg",
                "backdrop_path":"one-without-a-slash.jpg","adult":false}),
            film(102, "One", "2002-02-03"),
            film(103, "One More", "2001-05-06"),
            json!({"id":104,"title":"One","release_date":"2001-01-01","adult":true}),
            film(0, "One", "2001-01-01"),
            film(101, "One", "2001-02-03"),
        ],
        ("search/movie", "Café & Me") => vec![film(110, "Cafe and me!", "2003-01-01")],
        ("search/movie", "Many") => (120..127)
            .map(|id| film(id, if id < 122 { "Many" } else { "Too Many" }, "2004-01-01"))
            .collect(),
        ("search/tv", "Only a Show") => vec![show(130, "Only a Show", "2005-01-01")],
        ("search/multi", "No Year") => vec![
            json!({"id":140,"media_type":"movie","title":"No Year","release_date":""}),
            json!({"id":141,"media_type":"tv","name":"No Year","first_air_date":"2006-01-01"}),
            json!({"id":142,"media_type":"person","name":"No Year"}),
        ],
        ("search/movie", "Kept") => vec![film(150, "Kept", "2007-01-01")],
        ("search/movie", "Both") => vec![film(170, "Both", "2010-01-01")],
        ("search/movie", "Renewed") => vec![film(160, "Renewed Now", "2008-01-01")],
        ("search/movie" | "search/tv", _) => vec![],
        _ => return None,
    };
    Some(Data(json!({"page":1,"results":results})))
}
/// Each film is there once.
fn all_there(ask: &Ask) -> Option<Reply> {
    let title = ask.with["query"].as_str()?;
    let id = title.bytes().map(i64::from).sum();
    let results = match ask.what {
        "search/movie" => vec![film(id, title, "2000-01-01")],
        _ => vec![],
    };
    Some(Data(json!({"results":results})))
}

pub(super) const SITUATIONS: &[Situation] = &[
    Situation {
        name: "every way to find a film",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO screen_titles(id,kind,tmdb_id,title,original_title,year,fetched_at,detail_fetched_at,blanked_at,created_at,updated_at) VALUES
                  ('#b1','movie',1,'Seen Before',NULL,1990,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b2','movie',2,'On the Shélf',NULL,1991,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b3','movie',3,'In the Catalogue',NULL,1992,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b4','movie',150,'Kept and Other',NULL,2007,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b5','tv',5,'Something Kept','Kept',2007,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b6','movie',160,'Renewed',NULL,NULL,'@-40d',NULL,NULL,'@-60d','@-40d'),
                  ('#b7','movie',7,'Kept',NULL,2007,'@-200d',NULL,NULL,'@-200d','@-200d'),
                  ('#b8','movie',8,'Kept',NULL,2007,'@-9d',NULL,'@-8d','@-9d','@-9d'),
                  ('#b9','movie',9,'Same Name',NULL,1993,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b10','movie',10,'same name',NULL,1993,'@-9d','@-9d',NULL,'@-9d','@-9d'),
                  ('#b11','movie',170,'Both!',NULL,2010,'@-9d','@-9d',NULL,'@-9d','@-9d');
                 INSERT INTO watch_entries(id,user_id,title_id,kind,status,import_source,created_at,updated_at) VALUES
                  ('#91','me','#b1','movie','watched',NULL,'@-9d','@-9d'),('#92','me','#b2','movie','watched','letterboxd','@-9d','@-9d'),
                  ('#93','other','#b3','movie','watched','letterboxd','@-9d','@-9d');
                 INSERT INTO watch_logs(id,user_id,entry_id,logged_at,external_id,import_source,created_at,updated_at)
                  VALUES('#81','me','#91','@-9d','diary-1','letterboxd','@-9d','@-9d');
                 INSERT INTO watching_import_films(id,import_id,key,position,payload)
                  SELECT ('70000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'#e1','film '||n,n,
                    '{\"watchedOnly\":true,\"liked\":false,\"logs\":[]}'||r FROM jsonb_array_elements('[
                   {\"name\":\"Another Title\",\"year\":1900,\"logs\":[{\"externalId\":\"new\"},{\"externalId\":\"diary-1\"}]},
                   {\"name\":\"on the shelf\",\"year\":1991},
                   {\"name\":\"In The Catalogue\",\"year\":1992},
                   {\"name\":\" One \",\"year\":2001},
                   {\"name\":\"Café & Me\",\"year\":2003},
                   {\"name\":\"Many\",\"year\":2004},
                   {\"name\":\"Only a Show\",\"year\":2005},
                   {\"name\":\"No Year\"},
                   {\"name\":\"Kept\",\"year\":2007},
                   {\"name\":\"Renewed\",\"year\":2008},
                   {\"name\":\"Same Name\",\"year\":1993},
                   {\"name\":\"Nothing\",\"year\":2009},
                   {\"name\":\"Both\",\"year\":2010},
                   {\"name\":\"  \",\"year\":2009}]') WITH ORDINALITY a(r,n)",
            ),
            (Next, ""),
            (Twice, ""),
        ],
        answer,
    },
    Situation {
        name: "every way in which a film is imported",
        setup: FOUND,
        steps: &[
            (
                HandOver,
                "INSERT INTO screen_titles(id,kind,tmdb_id,title,fetched_at,created_at,updated_at)
                  SELECT ('b0000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,CASE WHEN n IN (5,6) THEN 'tv' ELSE 'movie' END,10+n,'Title '||n,'@-9d','@-9d','@-9d'
                  FROM generate_series(3,14) n;
                 INSERT INTO user_social_settings(user_id,watching_visibility) VALUES('me','followers');
                 INSERT INTO watch_entries(id,user_id,title_id,kind,status,rating,liked,created_at,updated_at,deleted_at) VALUES
                  ('#97','me','#b7','movie','watchlist',NULL,false,'@-9d','@-9d',NULL),('#98','me','#b8','movie','watched',9,true,'@-9d','@-9d',NULL),
                  ('#99','me','#b9','movie','watched',5,false,'@-9d','@-9d','@-8d');
                 INSERT INTO watch_logs(id,user_id,entry_id,logged_at,external_id,created_at,updated_at,deleted_at) VALUES
                  ('#81','me','#98','@-9d','diary-8','@-9d','@-9d',NULL),('#82','me','#99','@-9d','diary-9','@-9d','@-9d','@-8d');
                 DELETE FROM watching_import_films;
                 INSERT INTO watching_import_films(id,import_id,key,position,payload,decision,title_id,favourite_position,match_state)
                  SELECT ('70000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'#e1','film '||n,n,
                    jsonb_build_object('name','Film '||n,'watchedOnly',false,'liked',false,'logs','[]'::jsonb)||(r->'film'),
                    r->>'is',(r->>'title')::uuid,(r->>'favourite')::int,'done' FROM jsonb_array_elements('[
                   {\"is\":\"matched\",\"title\":\"#b1\",\"favourite\":4,\"film\":{\"liked\":true,\"shelfRating\":7,\"logs\":[
                     {\"externalId\":\"a\",\"watchedOn\":\"2024-02-29\",\"rating\":6,\"rewatch\":false,\"review\":\"Good\",\"tags\":[\"x\",\"y\"],\"source\":\"diary\"},
                     {\"externalId\":\"b\",\"watchedOn\":null,\"rating\":null,\"rewatch\":true,\"review\":\"\",\"tags\":[],\"source\":\"review\"}]}},
                   {\"is\":\"matched\",\"title\":\"#b2\",\"favourite\":2,\"film\":{\"watchlist\":true}},
                   {\"is\":\"review\",\"title\":\"#b3\",\"favourite\":3,\"film\":{\"logs\":[
                     {\"externalId\":\"c\",\"watchedOn\":\"2024-01-01\",\"rating\":4,\"tags\":[],\"source\":\"diary\"},
                     {\"externalId\":\"d\",\"watchedOn\":\"2024-01-09\",\"rating\":8,\"tags\":[],\"source\":\"diary\"},
                     {\"externalId\":\"e\",\"watchedOn\":\"2024-02-01\",\"rating\":2,\"tags\":[],\"source\":\"review\"}]}},
                   {\"is\":\"skipped\",\"title\":\"#b4\",\"film\":{\"watchedOnly\":true}},
                   {\"is\":\"matched\",\"title\":\"#b5\",\"favourite\":3,\"film\":{\"logs\":[{\"externalId\":\"f\",\"watchedOn\":\"2024-01-01\",\"tags\":[],\"source\":\"diary\"}]}},
                   {\"is\":\"matched\",\"title\":\"#b6\",\"film\":{\"watchlist\":true}},
                   {\"is\":\"matched\",\"title\":\"#b7\",\"favourite\":5,\"film\":{\"shelfRating\":3}},
                   {\"is\":\"matched\",\"title\":\"#b8\",\"favourite\":6,\"film\":{\"liked\":false,\"shelfRating\":1,\"logs\":[{\"externalId\":\"diary-8\",\"tags\":[]}]}},
                   {\"is\":\"matched\",\"title\":\"#b9\",\"film\":{\"logs\":[{\"externalId\":\"diary-9\",\"tags\":[]}]}},
                   {\"is\":\"review\",\"film\":{\"watchedOnly\":true}},
                   {\"is\":\"not_found\",\"title\":\"#b10\",\"film\":{\"watchedOnly\":true}},
                   {\"film\":{\"watchedOnly\":true}},
                   {\"is\":\"matched\",\"title\":\"#b11\",\"film\":{}},
                   {\"is\":\"matched\",\"title\":\"#b99\",\"film\":{\"watchedOnly\":true}},
                   {\"is\":\"matched\",\"title\":\"#b12\",\"film\":{\"shelfRating\":11}},
                   {\"is\":\"matched\",\"title\":\"#b13\",\"film\":{\"logs\":[{\"externalId\":\"g\",\"watchedOn\":\"2024-02-31\",\"tags\":[]}]}},
                   {\"is\":\"matched\",\"title\":\"#b1\",\"favourite\":1,\"film\":{\"watchedOnly\":true}}]') WITH ORDINALITY a(r,n)",
            ),
            (Next, ""),
            (Twice, ""),
        ],
        answer: |_| None,
    },
    Situation {
        name: "more films than one job takes, and more in the diary",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO watching_import_films(id,import_id,key,position,payload)
                  SELECT ('70000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'#e1','film '||n,n,
                   jsonb_build_object('name','Film '||n,'year',2000,'watchedOnly',false,'liked',false,'logs','[]'::jsonb) FROM generate_series(1,26) n",
            ),
            (Next, ""),
            (Next, ""),
            (
                HandOver,
                "DELETE FROM watching_imports; DELETE FROM watching_import_films;
                 INSERT INTO watching_imports(id,user_id,status,counts,created_at,updated_at) VALUES('#e1','me','preview','{}','@-4m','@-4m');
                 INSERT INTO screen_titles(id,kind,tmdb_id,title,fetched_at,created_at,updated_at) VALUES('#b1','movie',1,'Often','@-9d','@-9d','@-9d'),('#b2','movie',2,'Once','@-9d','@-9d','@-9d');
                 INSERT INTO watching_import_films(id,import_id,key,position,payload,decision,title_id,match_state)
                  SELECT CASE n WHEN 1 THEN '#71' ELSE '#72' END::uuid,'#e1','film '||n,n,jsonb_build_object('name','Film '||n,'watchedOnly',false,'liked',false,'logs',
                    (SELECT jsonb_agg(jsonb_build_object('externalId',n||'-'||lpad(i::text,3,'0'),'watchedOn','2024-01-01','tags','[]'::jsonb,'source','diary','rating',5))
                     FROM generate_series(1,CASE n WHEN 1 THEN 251 ELSE 1 END) i)),'matched',CASE n WHEN 1 THEN '#b1' ELSE '#b2' END::uuid,'done'
                  FROM generate_series(1,2) n;
                 UPDATE watching_imports SET status='running',confirm_generation=1;
                 INSERT INTO kamille_import_dispatch(id,actor,job,ref,generation,available_at) VALUES('#f2','me','letterboxd-import','#e1',1,'@-1m')",
            ),
            (Next, ""),
            (Next, ""),
        ],
        answer,
    },
    Situation {
        name: "TMDB fails now and then",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO screen_titles(id,kind,tmdb_id,title,year,fetched_at,created_at,updated_at)
                  VALUES('#b1','movie',1,'Film Known',2000,'@-9d','@-9d','@-9d');
                 INSERT INTO watching_import_films(id,import_id,key,position,payload)
                  SELECT ('70000000-0000-4000-8000-00000000000'||n)::uuid,'#e1','film '||n,n,jsonb_build_object('name',name,'year',2000,'logs','[]'::jsonb)
                  FROM unnest(ARRAY['Good','Falters','Good Too','Good Again','Fails','Known']) WITH ORDINALITY a(name,n)",
            ),
            (Next, ""),
        ],
        // The job looks for two of them once more after five seconds.
        answer: |ask| match (ask.what, ask.with["query"].as_str()?, ask.before) {
            ("search/movie", "Falters", 0) => Some(Status(500)),
            (_, "Fails" | "Known", _) => Some(Status(429)),
            _ => all_there(ask),
        },
    },
    Situation {
        name: "TMDB fails for most films",
        setup: MATCH,
        steps: &[(HandOver, THREE), (Next, ""), (Twice, "")],
        answer: |ask| match (ask.what, ask.with["query"].as_str()?) {
            ("search/movie", "Film 1") => Some(Status(401)),
            ("search/tv", "Film 2") => Some(Broken),
            ("search/movie", "Film 3") => Some(Data(json!({"results":null}))),
            _ => all_there(ask),
        },
    },
    Situation {
        name: "another process has some films",
        setup: MATCH,
        steps: &[
            (HandOver, THREE),
            (
                Next,
                "UPDATE watching_import_films SET claimed_at='@-4m' WHERE id='#71'; UPDATE watching_import_films SET claimed_at='@-2m' WHERE id='#72'",
            ),
            // The other one is gone, and its time is over.
            (Next, "UPDATE watching_import_films SET claimed_at='@-11m'"),
            (HandOver, CONFIRM),
            (Next, "UPDATE watching_import_films SET claimed_at='@-3m' WHERE id='#73'"),
            (Next, "UPDATE watching_import_films SET claimed_at='@-10m'"),
        ],
        answer: all_there,
    },
    Situation {
        name: "the import goes away while TMDB is asked",
        setup: MATCH,
        steps: &[(HandOver, THREE), (Next, ""), (Again, "")],
        answer: |ask| {
            let gone = "DELETE FROM watching_imports WHERE id='#e1'";
            Some(match ask.what {
                "search/movie" => Meanwhile(gone, json!({"results":[]})),
                _ => Data(json!({"results":[]})),
            })
        },
    },
    Situation {
        name: "another process takes a film while TMDB is asked",
        setup: MATCH,
        steps: &[(HandOver, THREE), (Next, ""), (Next, "")],
        answer: |ask| match (ask.what, ask.with["query"].as_str()?, ask.step) {
            ("search/movie", "Film 2", 1) => Some(Meanwhile(
                "UPDATE watching_import_films SET claimed_at='@-1m' WHERE id='#72'",
                json!({"results":[]}),
            )),
            ("search/movie", "Film 2", _) => None,
            _ => all_there(ask),
        },
    },
    Situation {
        name: "an import that was confirmed twice",
        setup: FOUND,
        steps: &[
            (HandOver, "UPDATE watching_imports SET confirm_generation=2"),
            (Next, ""),
            (
                HandOver,
                "INSERT INTO kamille_import_dispatch(id,actor,job,ref,generation,available_at) VALUES('#f3','me','letterboxd-import','#e1',2,'@-1m')",
            ),
            (Next, ""),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the person has chosen favourites of their own",
        setup: FOUND,
        steps: &[
            (
                HandOver,
                "UPDATE watching_import_films SET favourite_position=position;
                 INSERT INTO watch_entries(id,user_id,title_id,kind,status,favourite_position,created_at,updated_at)
                  VALUES('#91','me','#b2','movie','watchlist',3,'@-9d','@-9d')",
            ),
            (Next, ""),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the database refuses what was found",
        setup: MATCH,
        steps: &[
            (HandOver, THREE),
            (Next, "SELECT setval('refusals',-1)"),
            (
                Last,
                "UPDATE watching_import_films SET claimed_at=NULL; SELECT setval('refusals',-1)",
            ),
        ],
        answer: all_there,
    },
    Situation {
        name: "the database refuses what is imported",
        setup: FOUND,
        steps: &[
            (HandOver, ""),
            (Next, "SELECT setval('refusals',-1)"),
            (Last, "SELECT setval('refusals',-1)"),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the database refuses also that it failed",
        setup: FOUND,
        steps: &[
            (HandOver, ""),
            (Last, "SELECT setval('refusals',-2)"),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the phone is not told, and then not even the person",
        setup: FOUND,
        steps: &[
            (HandOver, ""),
            (NoPush(&Next), ""),
            (
                HandOver,
                "DELETE FROM notifications;
                 INSERT INTO user_preferences(user_id,preferences,created_at,updated_at)
                  VALUES('me','{\"notifications\":{\"inApp\":{\"importFinished\":false}}}','@-1d','@-1d');
                 INSERT INTO watching_imports(id,user_id,status,counts,created_at,updated_at) VALUES('#e2','me','matching','{}','@-5m','@-5m');
                 INSERT INTO kamille_import_dispatch(id,actor,job,ref,available_at) VALUES('#f3','me','letterboxd-match','#e2','@-1m')",
            ),
            (Next, ""),
            (
                HandOver,
                "UPDATE watching_imports SET status='running',confirm_generation=1 WHERE id='#e2';
                 INSERT INTO kamille_import_dispatch(id,actor,job,ref,generation,available_at) VALUES('#f4','me','letterboxd-import','#e2',1,'@-1m')",
            ),
            (Next, ""),
        ],
        answer: |_| None,
    },
    Situation {
        name: "the queue takes no job",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO watching_import_films(id,import_id,key,position,payload)
                  SELECT ('70000000-0000-4000-8000-'||lpad(n::text,12,'0'))::uuid,'#e1','film '||n,n,
                   jsonb_build_object('name','Film '||n,'year',2000,'watchedOnly',true,'liked',false,'logs','[]'::jsonb) FROM generate_series(1,26) n",
            ),
            (NoQueue(&Next), ""),
            (Again, ""),
            (HandOver, CONFIRM),
            // It is called failed, although most of its films are done.
            (NoQueue(&Last), ""),
        ],
        answer,
    },
    Situation {
        name: "jobs that fit no import",
        setup: FOUND,
        steps: &[
            (Odd("letterboxd-match", "{}"), ""),
            (Odd("letterboxd-match", r##"{"userId":"","importId":"#e1"}"##), ""),
            (Odd("letterboxd-match", r#"{"userId":"me","importId":"one"}"#), ""),
            (Odd("letterboxd-import", r##"{"userId":"me","importId":"#e1"}"##), ""),
            (
                Odd("letterboxd-import", r##"{"userId":"me","importId":"#e9","generation":1}"##),
                "",
            ),
            (
                Odd("letterboxd-import", r##"{"userId":"other","importId":"#e1","generation":1}"##),
                "",
            ),
            // It is at another step.
            (Odd("letterboxd-match", r##"{"userId":"me","importId":"#e1"}"##), ""),
        ],
        answer: |_| None,
    },
];

/// Without a key for TMDB.
pub(super) const NOT_SET_UP: &[Situation] = &[
    Situation {
        name: "only films that Kamille knows",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO screen_titles(id,kind,tmdb_id,title,year,fetched_at,created_at,updated_at)
                  SELECT ('b0000000-0000-4000-8000-00000000000'||n)::uuid,'movie',n,'Film '||n,2000,'@-9d','@-9d','@-9d' FROM generate_series(1,3) n",
            ),
            (Next, THREE),
        ],
        answer: |_| None,
    },
    Situation {
        name: "a film that only TMDB knows",
        setup: MATCH,
        steps: &[
            (
                HandOver,
                "INSERT INTO screen_titles(id,kind,tmdb_id,title,year,fetched_at,created_at,updated_at)
                  VALUES('#b1','movie',1,'Film 1',2000,'@-9d','@-9d','@-9d')",
            ),
            (Next, THREE),
            (Twice, ""),
        ],
        answer: |_| None,
    },
];
