//! What the jobs ask Spotify and what they leave in the database, whole, for one
//! account after another. `jobs/*.txt` hold it, a line for each request and row, so a
//! move of the code shows any difference. `scripts/queue-maintenance.sh` prepares the
//! database.
#![cfg(feature = "queue-rehearsal")]
use axum::{
    Router,
    body::{Body, to_bytes},
    extract::{Request, State},
    http::StatusCode,
    response::{IntoResponse, Response},
};
use chrono::{DateTime, Duration, Utc};
use kamille_platform::integration_key::Key;
use regex::{Captures, Regex};
use serde_json::{Map, Value, json};
use sqlx::{ConnectOptions, Connection, PgConnection, PgPool, Row, postgres::PgPoolOptions};
use std::{
    collections::{BTreeMap, HashMap},
    env,
    sync::{Arc, LazyLock, Mutex},
};

const ACCOUNT: &str = "a0000000-0000-4000-8000-000000000001";
/// Everything that belongs to the account, and what the jobs write besides.
const TABLES: [&str; 17] = [
    "integration_accounts",
    "integration_credentials",
    "integration_sync_state",
    "integration_sync_runs",
    "spotify_items",
    "spotify_plays",
    "spotify_play_sources",
    "spotify_list_entries",
    "spotify_playlist_owners",
    "spotify_playlist_reads",
    "spotify_playlist_tracks",
    "spotify_playlist_snapshots",
    "spotify_playlist_updates",
    "spotify_playlist_additions",
    "spotify_feed_settings",
    "notifications",
    "app_problems",
];

#[derive(Clone, Copy, Debug)]
enum Job {
    Poll,
    /// A poll while another process works on the account of the twin.
    PollBeside,
    /// A sync that the person asked for.
    Drain,
    /// The same on a server that has lost its encryption key.
    DrainWithoutKey,
    Link,
}

/// One request, as the stand-in for Spotify sees it.
struct Ask<'a> {
    path: &'a str,
    query: &'a HashMap<String, String>,
    token: &'a str,
    /// Which job of the scenario asks, from 0.
    job: usize,
    /// How often this job has asked for this path before.
    before: usize,
    start: DateTime<Utc>,
}
impl Ask<'_> {
    fn query(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }
    fn ago(&self, minutes: i64) -> String {
        (self.start - Duration::minutes(minutes)).to_rfc3339()
    }
}
enum Reply {
    Data(Value),
    Status(u16),
    Refused(u16, Value),
    /// Too many requests, and what `Retry-After` says.
    Wait(Option<&'static str>),
    /// Too many requests of one kind by all accounts together, and no time in the answer.
    Full,
    Broken,
    /// An answer that sends the job somewhere else.
    Moved(&'static str),
    /// Something that happens in the database before this answer comes.
    Meanwhile(&'static str, Value),
    /// Another process does this and keeps the account for four seconds, which is longer than
    /// one step waits.
    Beside(&'static str, Value),
}
use Reply::{Beside, Broken, Data, Full, Meanwhile, Moved, Refused, Status, Wait};

struct Scenario {
    name: &'static str,
    /// Changes the account before the first job.
    setup: &'static str,
    /// Each job with SQL that runs before it.
    jobs: &'static [(Job, &'static str)],
    answer: fn(&Ask) -> Option<Reply>,
}

fn song(id: &str) -> Value {
    json!({"id":id,"type":"track","name":format!("Song {id}"),
        "album":{"id":format!("Album{id}"),"name":format!("Album of {id}"),"images":[
            {"url":"http://example.test/plain"},{"url":format!("https://example.test/{id}")}]},
        "artists":[{"id":"Band","name":"The Band"},{"id":format!("Artist{id}"),"name":format!("Singer of {id}"),
            "images":[{"url":"https://example.test/singer"}]}]})
}
fn playlist(id: &str, owner: &str, snapshot: &str) -> Value {
    json!({"id":id,"name":format!("List {id}"),"public":true,"snapshot_id":snapshot,
        "owner":{"id":owner,"display_name":format!("Name of {owner}")},
        "description":"My <b>best</b> &amp;  brightest","tracks":{"total":4},
        "images":[{"url":"https://example.test/list"}]})
}
fn page(items: Vec<Value>, more: bool) -> Option<Reply> {
    let next = more.then_some("https://api.spotify.com/v1/more");
    Some(Data(json!({"items":items,"next":next,"total":items.len()})))
}

/// An account with everything: plays from several places, three pages of playlists,
/// kinds of entries that are no songs, a refused playlist and liked songs.
fn library(ask: &Ask) -> Option<Reply> {
    let first = ask.job == 0;
    let changed = ask.job >= 2;
    let at = |minutes| ask.ago(minutes);
    let entry = |song: Value, by: &str, minutes| json!({"item":song,"added_by":{"id":by},"added_at":at(minutes)});
    match ask.path {
        "/me" => Some(Data(json!({"id":"me"}))),
        "/me/player/recently-played" if first && ask.before == 0 => {
            let play = |song: Value, minutes, context: &str| json!({"track":song,"played_at":at(minutes),"context":{"uri":context}});
            let after = (ask.start - Duration::minutes(2)).timestamp_millis();
            Some(Data(json!({
                "items":[
                    play(song("A"), 2, "spotify:playlist:Mine"),
                    play(song("B"), 5, "spotify:user:old:playlist:Theirs"),
                    play(song("C"), 6, "spotify:album:C"),
                    play(song("D"), 7, "spotify:playlist:Gone"),
                    play(song("D"), 8, "spotify:playlist:Known"),
                    play(json!({"id":null}), 9, ""),
                    play(song("Later"), -60, ""),
                ],
                "next":format!("https://api.spotify.com/v1/me/player/recently-played?limit=50&after={after}"),
            })))
        }
        "/me/player/recently-played" => page(vec![], false),
        "/me/top/tracks" => match ask.query("time_range") {
            "short_term" => page(vec![song("A"), json!({"id":null}), song("B")], false),
            "medium_term" => page(vec![song("B"), song("A")], false),
            _ => page(vec![], false),
        },
        "/me/top/artists" if ask.query("time_range") == "long_term" => page(
            vec![json!({"id":"Band","name":"The Band"}), json!({"id":null})],
            false,
        ),
        "/me/top/artists" => page(vec![], false),
        "/me/playlists" => match ask.query("offset") {
            "0" => {
                let mine = playlist("Mine", "me", if changed { "second" } else { "first" });
                page(
                    vec![
                        mine,
                        playlist("Theirs", "them", "theirs"),
                        json!({"id":null}),
                    ],
                    true,
                )
            }
            "50" => {
                let mut mixed = playlist("Mixed", "me", "mixed");
                mixed["public"] = json!(false);
                mixed["images"] = json!([]);
                mixed["description"] = json!("");
                page(vec![mixed, playlist("Mine", "me", "twice")], true)
            }
            _ => {
                let mut nobody = playlist("Nobody", "", "nobody");
                nobody["owner"] = Value::Null;
                nobody["items"] = json!({"total":1});
                page(
                    vec![playlist("Official", "spotify", "official"), nobody],
                    false,
                )
            }
        },
        "/playlists/Mine/items" if changed => page(
            vec![entry(song("E"), "me", 50), entry(song("F"), "me", 1)],
            false,
        ),
        "/playlists/Mine/items" => match ask.query("offset") {
            "0" => page(
                vec![
                    entry(song("A"), "me", 30),
                    entry(song("D"), "them", 40),
                    json!({"item":null}),
                ],
                true,
            ),
            _ => page(vec![entry(song("E"), "me", 50)], false),
        },
        "/playlists/Mixed/items" => {
            let local = json!({"is_local":true,"added_at":at(70),"track":{"name":"My File","type":"track","id":null,
                "artists":[{"name":"Me"},{"name":""}],"album":{"name":"My Tape"}}});
            let bare = json!({"is_local":true,"added_at":null,"track":{"name":"Bare File","artists":[],"album":{"name":""}}});
            let episode = json!({"added_at":at(71),"item":{"id":"Episode","type":"episode","name":"An Episode",
                "show":{"name":"A Podcast","images":[{"url":"https://example.test/show"}]}}});
            let odd =
                json!({"added_at":at(72),"item":{"id":"Odd","type":"chapter","name":"A Chapter"}});
            let broken = json!({"added_at":at(73),"item":{"id":"Half","type":"track","name":"No Album","artists":[]}});
            page(vec![local, bare, episode, odd, broken], false)
        }
        "/playlists/Theirs/items" => Some(Status(403)),
        "/playlists/Official/items" => page(vec![], false),
        "/playlists/Nobody/items" => Some(Status(404)),
        "/me/tracks" if changed => page(
            vec![entry(song("F"), "", 1), entry(song("A"), "", 10)],
            false,
        ),
        "/me/tracks" => page(
            vec![entry(song("A"), "", 10), entry(song("G"), "", 60 * 24 * 20)],
            false,
        ),
        "/playlists/Gone" => Some(Status(404)),
        "/playlists/Known" => Some(Data(playlist("Known", "them", "known"))),
        "/tracks" => Some(Data(
            json!({"tracks":ask.query("ids").split(',').map(song).collect::<Vec<_>>()}),
        )),
        "/token" => Some(Data(json!({"access_token":"renewed","expires_in":3600}))),
        _ => None,
    }
}
/// A library with few requests, for what goes wrong in it.
fn small(ask: &Ask) -> Option<Reply> {
    match ask.path {
        "/me/player/recently-played" | "/me/top/tracks" | "/me/top/artists" | "/me/tracks" => {
            page(vec![], false)
        }
        "/me/playlists" => page(vec![playlist("Mine", "me", "first")], false),
        "/playlists/Mine/items" => {
            let row = |id| json!({"item":song(id),"added_by":{"id":"me"},"added_at":ask.ago(30)});
            match ask.query("offset") {
                "0" => page(vec![row("A"), row("B")], true),
                _ => page(vec![row("C")], false),
            }
        }
        _ => library(ask),
    }
}

const FULL_AGAIN: &str =
    "UPDATE integration_sync_state SET last_full_sync_at=NULL,cursor=cursor-'retryAt'";
const ASKED: &str = "INSERT INTO kamille_api_sync_jobs(account_id,generation,reason)
    SELECT id,gen_random_uuid(),'manual' FROM integration_accounts";
/// Somebody asks who does not know of any wait yet.
const ONE_ASKS: &str = "UPDATE integration_sync_state SET cursor='{}' WHERE account_id IN
      (SELECT id FROM integration_accounts WHERE user_id='me');
    INSERT INTO kamille_api_sync_jobs(account_id,generation,reason)
    SELECT id,gen_random_uuid(),'manual' FROM integration_accounts WHERE user_id='me'";
const EXPIRED: &str =
    "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')-interval '1 minute'";
const NO_FEED: &str =
    "DELETE FROM spotify_feed_settings; UPDATE integration_accounts SET scopes='{}'";
const RETRY_NOW: &str = "UPDATE integration_sync_state SET last_full_sync_at=NULL,cursor=cursor-'retryAt';
    UPDATE spotify_playlist_reads SET retry_at=now()-interval '1 minute' WHERE retry_at IS NOT NULL";

/// Everything that failed is due again.
const ONE_EXPIRED: &str = "UPDATE integration_sync_state SET last_full_sync_at=NULL;
    UPDATE spotify_playlist_reads SET retry_at=now()-interval '1 minute' WHERE retry_at IS NOT NULL;
    UPDATE spotify_playlist_reads SET refresh_at=now()-interval '1 minute' WHERE playlist_id='Expired'";
/// The unfinished one has lost the page that it got.
const EVERY_STATE: &str = "UPDATE integration_sync_state SET last_full_sync_at=NULL;
    UPDATE spotify_playlist_reads SET retry_at=now()-interval '1 minute' WHERE playlist_id='Refused';
    UPDATE spotify_playlist_reads SET refresh_at=now()-interval '1 minute' WHERE playlist_id='Expired';
    UPDATE spotify_playlist_reads SET staged_snapshot_id='first',staged_offset=1 WHERE playlist_id='Unfinished'";
/// Somebody else with the same account of Spotify and the same tokens. The jobs take the
/// accounts in any order, and so it does not show which one came first.
const TWIN: &str = "INSERT INTO \"user\"(id,name,email,created_at,updated_at) VALUES('twin','Twin','twin@example.test',now(),now());
    CREATE TEMP TABLE twin AS SELECT (jsonb_populate_record(a,jsonb_build_object('id',gen_random_uuid(),'user_id','twin'))).* FROM integration_accounts a;
    INSERT INTO integration_accounts SELECT * FROM twin;
    INSERT INTO integration_sync_state SELECT (jsonb_populate_record(s,jsonb_build_object('id',gen_random_uuid(),'account_id',twin.id))).* FROM integration_sync_state s,twin;
    INSERT INTO spotify_feed_settings SELECT (jsonb_populate_record(s,jsonb_build_object('account_id',twin.id))).* FROM spotify_feed_settings s,twin;
    INSERT INTO integration_credentials SELECT (jsonb_populate_record(s,jsonb_build_object('id',gen_random_uuid(),'account_id',twin.id))).* FROM integration_credentials s,twin;
    DROP TABLE twin";
/// The access of the other process is the text of the old refresh token, to tell them apart.
const RENEWED: &str = "WITH held AS (SELECT FROM integration_accounts FOR UPDATE)
    UPDATE integration_credentials SET access_token_enc=refresh_token_enc,access_token_iv=refresh_token_iv,
      expires_at=(now() AT TIME ZONE 'UTC')+interval '1 hour' WHERE EXISTS(SELECT FROM held)";
const NEVER_SAVED: &str = "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')-interval '1 minute';
    CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'not now'; END $$;
    CREATE TRIGGER refuse BEFORE UPDATE ON integration_credentials FOR EACH ROW EXECUTE FUNCTION refuse()";
/// The function of the jobs does its work, and then says nothing about a renewal. It stays the
/// same function for the connections that know it already.
const ANSWER_LOST: &str = "UPDATE integration_credentials SET expires_at=(now() AT TIME ZONE 'UTC')-interval '1 minute';
    DO $do$ BEGIN EXECUTE replace(pg_get_functiondef('kamille_worker_spotify(uuid,text,jsonb)'::regprocedure),
      'public.kamille_worker_spotify(','public.kept_worker_spotify('); END $do$;
    CREATE OR REPLACE FUNCTION kamille_worker_spotify(ref uuid,op text,d jsonb) RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER AS $$
      DECLARE answer jsonb:=public.kept_worker_spotify(ref,op,d);
      BEGIN RETURN CASE WHEN op<>'renew' THEN answer END; END $$";
const ANSWER_BACK: &str = "DO $do$ BEGIN EXECUTE replace(pg_get_functiondef('kept_worker_spotify(uuid,text,jsonb)'::regprocedure),
      'public.kept_worker_spotify(','public.kamille_worker_spotify('); END $do$;
    DROP FUNCTION kept_worker_spotify";
/// What `kamille_worker_spotify_link` changes for somebody who was connected before. The two
/// tokens change places, so that the new ones differ from the old ones.
const CONNECTED: &str = "UPDATE integration_credentials SET id=gen_random_uuid(),
      access_token_enc=refresh_token_enc,access_token_iv=refresh_token_iv,
      refresh_token_enc=access_token_enc,refresh_token_iv=access_token_iv,
      expires_at=(now() AT TIME ZONE 'UTC')+interval '1 hour',
      created_at=now() AT TIME ZONE 'UTC',updated_at=now() AT TIME ZONE 'UTC';
    DELETE FROM integration_sync_runs;
    UPDATE integration_sync_state SET last_status=NULL,last_error=NULL,last_full_sync_at=NULL";
/// Everything that is kept for some time is past it. A person asks for a sync, too.
const ALL_EXPIRED: &str = "DO $$ DECLARE name text; BEGIN FOR name IN SELECT table_name FROM information_schema.columns
      WHERE table_schema='public' AND table_name LIKE 'spotify_%' AND column_name='expires_at' LOOP
    EXECUTE format('UPDATE %I SET first_read_at=first_read_at-make_interval(days=>40),expires_at=expires_at-make_interval(days=>40)',name);
    END LOOP; END $$;
    INSERT INTO kamille_api_sync_jobs(account_id,generation,reason)
    SELECT id,gen_random_uuid(),'manual' FROM integration_accounts ON CONFLICT DO NOTHING";
const DAY_LATER: &str = "UPDATE integration_sync_state
    SET cursor=jsonb_set(cursor,'{unavailable,0,checkedAt}',to_jsonb((cursor#>>'{unavailable,0,checkedAt}')::bigint-86400000))";

/// The first four run again without `SPOTIFY_INSIGHTS` and without prepared statements.
/// Two of them ask for something else then, and together they use every SQL function.
const SCENARIOS: &[Scenario] = &[
    Scenario {
        name: "a whole library, nothing new, and then a sync by hand after changes",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, ""), (Job::Drain, ASKED)],
        answer: library,
    },
    Scenario {
        name: "songs without details, and no right to the liked songs",
        setup: "DELETE FROM spotify_feed_settings; UPDATE integration_accounts SET scopes='{}';
            INSERT INTO spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
            SELECT id,created_at AT TIME ZONE 'UTC',created_at AT TIME ZONE 'UTC'+interval '20 days',
                created_at AT TIME ZONE 'UTC'-n*interval '1 hour','Old'||n
            FROM integration_accounts, generate_series(1,3) n",
        jobs: &[(Job::Poll, ""), (Job::Poll, ""), (Job::Poll, DAY_LATER)],
        answer: |ask| match ask.path {
            "/tracks" => Some(Data(json!({"tracks":[song("Old1"), null_song(), song("Old3")]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "connecting another account of Spotify",
        setup: "",
        jobs: &[(Job::Link, "code"), (Job::Link, "code"), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Data(json!({"access_token":"linked","refresh_token":"kept","expires_in":3600,"scope":"user-library-read"}))),
            ("/token", _) => Some(Data(json!({"access_token":"linked","refresh_token":"kept","expires_in":3600}))),
            ("/me", 0) => Some(Data(json!({"id":"other"}))),
            ("/me", 1) => Some(Data(json!({"id":"old name","account_id":"stable"}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "two accounts, of which the first one fails",
        setup: TWIN,
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/me/player/recently-played" if ask.before == 0 => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that ended before the sync and again during it",
        setup: EXPIRED,
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/token" if ask.before == 0 => {
                Some(Data(json!({"access_token":"second","refresh_token":"new","expires_in":3600})))
            }
            "/token" => Some(Data(json!({"access_token":"third","expires_in":1800}))),
            "/me/top/tracks" if ask.token == "Bearer second" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "access that stays refused",
        setup: "",
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/me/player/recently-played" => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a grant that the person withdrew",
        setup: EXPIRED,
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match ask.path {
            "/token" => Some(Refused(400, json!({"error":"invalid_grant"}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a grant that fails, then one without a token",
        setup: EXPIRED,
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Refused(400, json!({"error":"invalid_client"}))),
            ("/token", 1) => Some(Data(json!({"expires_in":3600}))),
            ("/token", _) => Some(Data(json!({"access_token":"endless","expires_in":0}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "an account that Spotify does not let in",
        setup: "",
        jobs: &[(Job::Drain, ASKED), (Job::Drain, "")],
        answer: |ask| match ask.path {
            "/me/player/recently-played" => Some(Status(403)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "too many requests in the middle of a playlist, and going on from there",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, ""), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/playlists/Mine/items", 0) if ask.query("offset") == "2" => Some(Wait(Some("7200"))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "too many requests without a time, and with a strange one",
        setup: "",
        jobs: &[(Job::Drain, ASKED), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/player/recently-played", 0) => Some(Wait(None)),
            ("/me/player/recently-played", _) => Some(Wait(Some("-5"))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "too many requests, and a time that is years away",
        setup: "",
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/me/player/recently-played" => Some(Wait(Some("2000000000"))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "three new playlists that fail, waiting for them, and then again",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, RETRY_NOW)],
        answer: |ask| match ask.path {
            "/me/playlists" => page(
                ["One", "Two", "Three", "Four"].map(|id| playlist(id, "me", "first")).into(),
                false,
            ),
            "/playlists/Two/items" if ask.job == 0 => Some(Broken),
            "/playlists/One/items" | "/playlists/Three/items" | "/playlists/Four/items" if ask.job == 0 => {
                Some(Status(500))
            }
            path if path.starts_with("/playlists/") => page(vec![], false),
            _ => small(ask),
        },
    },
    Scenario {
        name: "playlists that fail every time, and others that still get their turn",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, ONE_EXPIRED), (Job::Poll, ONE_EXPIRED)],
        answer: |ask| match ask.path {
            "/me/playlists" => {
                let lists = ["Changed", "Expired", "One", "Two", "Three", "Four"];
                let lists = lists.map(|id| {
                    let changed = id == "Changed" && ask.job > 0;
                    playlist(id, "me", if changed { ["second", "third"][ask.job - 1] } else { "first" })
                });
                let mut lists = Vec::from(lists);
                // First those that work, so that they are read once. Later last.
                if ask.job > 0 {
                    lists.reverse();
                }
                page(lists, false)
            }
            "/playlists/Changed/items" | "/playlists/Expired/items" => {
                page(vec![json!({"item":song("A"),"added_at":ask.ago(30)})], false)
            }
            path if path.starts_with("/playlists/") => Some(Status(500)),
            "/me/tracks" => page(vec![json!({"item":song(["B", "C", "D"][ask.job]),"added_at":ask.ago(30)})], false),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a changed playlist that fails, waiting for it, and then by hand",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN), (Job::Drain, ASKED)],
        answer: |ask| match ask.path {
            "/me/playlists" => {
                let version = if ask.job == 0 { "first" } else { "second" };
                page(vec![playlist("Mine", "them", version)], false)
            }
            "/playlists/Mine/items" if ask.job == 1 => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a new shared playlist that fails once, and then by hand",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Drain, ASKED), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match ask.path {
            "/playlists/Mine/items" if ask.job == 0 => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "playlists in every state, which has an order",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, EVERY_STATE), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match ask.path {
            "/me/playlists" => {
                let mut ids = vec!["Same", "Refused", "Expired", "Changed", "New", "Unfinished"];
                ids.retain(|id| ask.job > 0 || *id != "New");
                let version = |id: &str| if ask.job > 0 && id == "Changed" { "second" } else { "first" };
                page(ids.into_iter().map(|id| playlist(id, "them", version(id))).collect(), false)
            }
            "/playlists/Refused/items" if ask.job == 0 => Some(Status(403)),
            path if path.starts_with("/playlists/") => {
                page(vec![json!({"item":song("A"),"added_at":ask.ago(30)})], false)
            }
            _ => small(ask),
        },
    },
    Scenario {
        name: "liked songs that fail",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, ""), (Job::Drain, ASKED)],
        answer: |ask| match ask.path {
            "/me/tracks" => Some(Status(502)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "too many requests in the middle of the liked songs, and going on from there",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job, ask.query("offset")) {
            ("/me/tracks", 0, "2") => Some(Wait(Some("1"))),
            ("/me/tracks", _, offset) => {
                let row = json!({"item":song(&format!("Liked{offset}")),"added_at":ask.ago(30)});
                page(vec![row], offset != "2")
            }
            _ => small(ask),
        },
    },
    Scenario {
        name: "a playlist that goes on, whose additions cannot be read again at first",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job, ask.query("offset")) {
            ("/playlists/Mine/items", 0, "2") => Some(Wait(Some("1"))),
            ("/playlists/Mine/items", 1, "0") => Some(Status(500)),
            ("/playlists/Mine/items", 2, "0") => Some(Status(404)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a playlist that goes on, and then access to it stays refused",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job, ask.query("offset")) {
            ("/playlists/Mine/items", 0, "2") => Some(Wait(Some("1"))),
            ("/playlists/Mine/items", 1, "0") => Some(Status(401)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "songs that came and went before too many requests end the run",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/playlists", _) => {
                let version = ["first", "second"][ask.job];
                page(vec![playlist("Other", "them", version), playlist("Busy", "them", version)], false)
            }
            ("/playlists/Busy/items", 1) => Some(Wait(Some("7200"))),
            ("/playlists/Other/items", job) => {
                let songs = [vec!["A", "B"], vec!["B", "C", "D"]][job].clone();
                let row = |id| json!({"item":song(id),"added_at":ask.ago(30)});
                page(songs.into_iter().map(row).collect(), false)
            }
            ("/playlists/Busy/items", _) => page(vec![], false),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a play from a playlist that cannot be looked up",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/player/recently-played", 0) => page(
                vec![json!({"track":song("A"),"played_at":ask.ago(3),"context":{"uri":"spotify:playlist:Known"}})],
                false,
            ),
            ("/playlists/Known", 0) => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "songs without details that Spotify does not hand out",
        setup: "INSERT INTO spotify_plays(account_id,first_read_at,expires_at,played_at,track_id)
            SELECT id,created_at AT TIME ZONE 'UTC',created_at AT TIME ZONE 'UTC'+interval '20 days',
                created_at AT TIME ZONE 'UTC'-interval '1 hour','Old' FROM integration_accounts",
        jobs: &[(Job::Drain, ASKED)],
        answer: |ask| match ask.path {
            "/tracks" => Some(Status(403)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "answers that are not what was asked for",
        setup: NO_FEED,
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN), (Job::Poll, FULL_AGAIN)],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/player/recently-played", 0) => Some(Broken),
            ("/me/player/recently-played", 3) => Some(Data(json!({"items":[],"more":"x".repeat(8 << 20)}))),
            ("/me/player/recently-played", 1) => Some(Data(json!({"items":[{"track":song("A"),"played_at":"today"}]}))),
            ("/me/top/artists", 2) => Some(Data(json!({"items":[{"id":"Nameless"}]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a sync by hand without the encryption key",
        setup: "",
        jobs: &[(Job::DrainWithoutKey, ASKED), (Job::Drain, ASKED)],
        answer: small,
    },
    Scenario {
        name: "nobody asked, or the account has no credentials",
        setup: "DELETE FROM integration_credentials",
        jobs: &[(Job::Drain, ""), (Job::Drain, ASKED), (Job::Link, "")],
        answer: small,
    },
    Scenario {
        name: "two accounts, of which one is busy in the database",
        setup: TWIN,
        jobs: &[(Job::PollBeside, ""), (Job::PollBeside, FULL_AGAIN)],
        answer: |ask| match ask.path {
            "/me/player/recently-played" if ask.job == 0 => Some(Status(500)),
            _ => small(ask),
        },
    },
    Scenario {
        name: "two accounts, of which the first one asks too often",
        setup: TWIN,
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job, ask.before) {
            ("/me/player/recently-played", 0, 0) => Some(Wait(Some("7200"))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "what was kept has expired, and nobody removed it yet",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, ALL_EXPIRED), (Job::Drain, ALL_EXPIRED)],
        answer: library,
    },
    Scenario {
        name: "access that another process renews at the same time",
        setup: EXPIRED,
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Meanwhile(
                "UPDATE integration_credentials SET access_token_enc=refresh_token_enc,access_token_iv=refresh_token_iv",
                json!({"access_token":"late","refresh_token":"lost","expires_in":3600}),
            )),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a new refresh token that cannot be saved at once",
        setup: EXPIRED,
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/token" => Some(Beside("SELECT FROM integration_accounts FOR UPDATE", json!({"access_token":"second","refresh_token":"new","expires_in":3600}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "another process that renews the access while the new refresh token waits",
        setup: EXPIRED,
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Beside(RENEWED, json!({"access_token":"late","refresh_token":"lost","expires_in":3600}))),
            ("/token", _) => None,
            _ => small(ask),
        },
    },
    Scenario {
        name: "a new refresh token that cannot be saved at all",
        setup: NEVER_SAVED,
        jobs: &[(Job::Poll, ""), (Job::Poll, "DROP FUNCTION refuse CASCADE")],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Data(json!({"access_token":"second","refresh_token":"new","expires_in":3600}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a new refresh token that is saved, but the answer gets lost",
        setup: ANSWER_LOST,
        jobs: &[(Job::Poll, ""), (Job::Poll, ANSWER_BACK)],
        answer: |ask| match (ask.path, ask.job) {
            ("/token", 0) => Some(Data(json!({"access_token":"second","refresh_token":"new","expires_in":3600}))),
            ("/token", _) => None,
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who connects again in the middle of a run",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/tracks", 0) => Some(Meanwhile("DELETE FROM integration_sync_runs", json!({"items":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "a person who connects again in the middle of a run, and has other access then",
        setup: "",
        jobs: &[(Job::Poll, ""), (Job::Poll, "")],
        answer: |ask| match (ask.path, ask.job) {
            ("/me/tracks", 0) => Some(Meanwhile(CONNECTED, json!({"items":[]}))),
            _ => small(ask),
        },
    },
    Scenario {
        name: "an answer that sends the job somewhere else",
        setup: "",
        jobs: &[(Job::Poll, "")],
        answer: |ask| match ask.path {
            "/me/player/recently-played" => Some(Moved("/api.spotify.com/v1/me/tracks")),
            _ => small(ask),
        },
    },
    Scenario {
        name: "connections that fail",
        setup: "",
        jobs: &[
            (Job::Link, "code"),
            (Job::Link, "code"),
            (Job::Link, "code"),
            (Job::Link, "code"),
            (Job::Link, "someone else"),
            (Job::Link, "x\u{1}"),
        ],
        answer: |ask| match (ask.path, ask.job) {
            ("/me", 0) => Some(Status(403)),
            ("/token", 1) => Some(Refused(400, json!({"error":"invalid_grant"}))),
            ("/token", 2) => Some(Data(json!({"access_token":"linked","expires_in":3600}))),
            ("/token", _) => Some(Data(json!({"access_token":"linked","refresh_token":"kept","expires_in":3600}))),
            ("/me", _) => Some(Data(json!({"id":""}))),
            _ => None,
        },
    },
    // It has to be the last one: after it this process asks Spotify nothing more.
    Scenario {
        name: "two accounts, when Spotify refuses one kind of request to all",
        setup: TWIN,
        jobs: &[(Job::Poll, ""), (Job::Poll, FULL_AGAIN), (Job::Drain, ONE_ASKS)],
        answer: |ask| match ask.path {
            "/me/player/recently-played" => Some(Full),
            _ => small(ask),
        },
    },
];
fn null_song() -> Value {
    json!({"id":null})
}

/// What the stand-in knows while a job runs.
struct Running {
    start: DateTime<Utc>,
    answer: fn(&Ask) -> Option<Reply>,
    job: usize,
    asked: Vec<Value>,
    before: HashMap<String, usize>,
}
/// The jobs that run, and the database for what happens meanwhile.
type Service = (Arc<Mutex<Option<Running>>>, PgPool);

async fn spotify(State((service, owner)): State<Service>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let body = String::from_utf8(to_bytes(body, 4096).await.unwrap().into()).unwrap();
    let address = parts.uri.to_string();
    let url = url::Url::parse(&format!("http://local{address}")).unwrap();
    let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
    let token = parts.headers["authorization"].to_str().unwrap();
    let path = url
        .path()
        .trim_start_matches("/api.spotify.com/v1")
        .trim_start_matches("/accounts.spotify.com/api");
    let mut form: Vec<(String, String)> = url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect();
    form.sort();
    let mut asked = json!({"request":format!("{} {address}", parts.method),"token":token});
    if !form.is_empty() {
        asked["form"] = json!(form.into_iter().collect::<BTreeMap<_, _>>());
    }
    let reply = {
        let mut running = service.lock().unwrap();
        let running = running.as_mut().unwrap();
        running.asked.push(asked);
        let before = running.before.entry(path.to_owned()).or_default();
        let ask = Ask {
            path,
            query: &query,
            token,
            job: running.job,
            before: *before,
            start: running.start,
        };
        *before += 1;
        (running.answer)(&ask).unwrap_or_else(|| panic!("{address}"))
    };
    match reply {
        Data(data) => axum::Json(data).into_response(),
        Status(code) => (StatusCode::from_u16(code).unwrap(), "{}").into_response(),
        Refused(code, data) => {
            (StatusCode::from_u16(code).unwrap(), axum::Json(data)).into_response()
        }
        Wait(time) => {
            let mut reply = Response::new(Body::empty());
            *reply.status_mut() = StatusCode::TOO_MANY_REQUESTS;
            if let Some(time) = time {
                let headers = reply.headers_mut();
                headers.insert("retry-after", time.parse().unwrap());
            }
            reply
        }
        Full => {
            let data = json!({"error":{"status":429,"reason":"QUOTA_EXCEEDED"}});
            (StatusCode::TOO_MANY_REQUESTS, axum::Json(data)).into_response()
        }
        Broken => "<html>".into_response(),
        Moved(place) => (StatusCode::FOUND, [("location", place)]).into_response(),
        Beside(sql, data) => {
            let mut other = hold(&owner, sql).await;
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(4)).await;
                sqlx::query("COMMIT").execute(&mut other).await.unwrap();
                other.close().await.unwrap();
            });
            axum::Json(data).into_response()
        }
        Meanwhile(sql, data) => {
            sqlx::raw_sql(sql).execute(&owner).await.unwrap();
            axum::Json(data).into_response()
        }
    }
}

/// Every time as its distance to the start of the scenario. Those of the clock get a
/// `~`, and are right to the minute.
struct Times(DateTime<Utc>);
impl Times {
    fn name(&self, microseconds: i64) -> Option<String> {
        const MINUTE: i64 = 60_000_000;
        let distance = microseconds - self.0.timestamp_micros();
        let about = if distance % MINUTE == 0 { "" } else { "~" };
        let minutes = (distance + distance.signum() * MINUTE / 2) / MINUTE;
        (minutes.abs() < 400 * 24 * 60).then(|| format!("<start {about}{minutes:+} min>"))
    }
    fn text(&self, text: &str) -> String {
        static TIME: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?)(?:\+00:00|Z)?|\b\d{13}\b")
                .unwrap()
        });
        let named = TIME.replace_all(text, |found: &Captures| {
            let at = match found.get(1) {
                Some(time) => format!("{}Z", time.as_str())
                    .parse::<DateTime<Utc>>()
                    .unwrap()
                    .timestamp_micros(),
                None => found[0].parse::<i64>().unwrap() * 1000,
            };
            self.name(at).unwrap_or_else(|| found[0].to_owned())
        });
        named.into_owned()
    }
    fn replace(&self, value: &mut Value) {
        static ID: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$").unwrap()
        });
        match value {
            Value::String(text) if ID.is_match(text) => *text = "<id>".into(),
            Value::String(text) => *text = self.text(text),
            Value::Number(number) if number.as_i64().is_some_and(|n| n > 1_000_000_000_000) => {
                let name = self.name(number.as_i64().unwrap() * 1000);
                *value = name.map_or_else(|| value.clone(), |name| json!({"milliseconds":name}));
            }
            Value::Array(items) => items.iter_mut().for_each(|item| self.replace(item)),
            Value::Object(fields) => fields.values_mut().for_each(|item| self.replace(item)),
            _ => {}
        }
    }
}

const KEY: &str = "INTEGRATIONS_KMS_KEY";
fn key() -> Key {
    Key::load().unwrap()
}
/// The text instead of each cipher, because every run encrypts anew.
fn open(row: &mut Map<String, Value>) {
    for name in ["details", "access_token", "refresh_token"] {
        let (cipher, iv) = (format!("{name}_enc"), format!("{name}_iv"));
        let (Some(cipher), Some(iv)) = (row.remove(&cipher), row.remove(&iv)) else {
            continue;
        };
        let text = match (cipher.as_str(), iv.as_str()) {
            (Some(cipher), Some(iv)) => key().open(cipher, iv).unwrap(),
            _ => continue,
        };
        let value = serde_json::from_str(&text).unwrap_or(json!(text));
        row.insert(name.into(), value);
    }
}
/// A table that is as after the last job takes one line.
async fn rows(
    owner: &PgPool,
    times: &Times,
    last: &mut HashMap<&'static str, Vec<String>>,
) -> Vec<String> {
    let mut lines = vec![];
    for table in TABLES {
        let sql = format!("SELECT to_jsonb(t) FROM public.{table} t");
        let found: Vec<Value> = sqlx::query_scalar(&sql).fetch_all(owner).await.unwrap();
        let mut rows = vec![];
        for mut row in found {
            let fields = row.as_object_mut().unwrap();
            open(fields);
            // The same in every row, or about the hour of the run.
            for name in ["account_id", "user_id", "hour", "day"] {
                fields.remove(name);
            }
            fields.retain(|_, value| !value.is_null());
            times.replace(&mut row);
            rows.push(format!("  {table} {row}"));
        }
        rows.sort();
        // A day that ends in between makes two updates of one.
        if table == "spotify_playlist_updates" {
            rows.dedup();
        }
        if last.get(table).is_some_and(|last| *last == rows) {
            if !rows.is_empty() {
                lines.push(format!("  {table} as before"));
            }
            continue;
        }
        lines.extend_from_slice(&rows);
        last.insert(table, rows);
    }
    lines
}

/// Another process that keeps what this SQL locks, until its connection ends.
async fn hold(owner: &PgPool, sql: &'static str) -> PgConnection {
    let mut other = owner.connect_options().connect().await.unwrap();
    for sql in ["BEGIN", sql] {
        sqlx::query(sql).execute(&mut other).await.unwrap();
    }
    other
}

/// A ticket of the website, as it asks the worker to connect an account.
async fn ticket(owner: &PgPool, code: &str) {
    let id = uuid::Uuid::new_v4();
    let user = if code == "someone else" { "them" } else { "me" };
    let text =
        json!({"id":id,"user":user,"provider":"spotify","operation":"link","data":{"code":code}});
    let (cipher, nonce) = key().seal(&text.to_string()).unwrap();
    sqlx::query(
        "INSERT INTO kamille_api_provider_jobs(id,user_id,provider,operation,cipher,nonce)
         VALUES($1,'me','spotify','link',$2,$3)",
    )
    .bind(id)
    .bind(cipher)
    .bind(nonce)
    .execute(owner)
    .await
    .unwrap();
}

async fn play(
    owner: &PgPool,
    worker: &PgPool,
    service: &Service,
    scenario: &Scenario,
) -> Vec<String> {
    let start = DateTime::from_timestamp_millis(Utc::now().timestamp_millis()).unwrap();
    let times = Times(start);
    for sql in [
        "DELETE FROM kamille_api_provider_jobs",
        "DELETE FROM app_problems",
        "DELETE FROM public.\"user\" WHERE id IN ('me','twin')",
        "INSERT INTO public.\"user\"(id,name,email,created_at,updated_at) VALUES('me','Me','me@example.test',now(),now())",
    ] {
        sqlx::query(sql).execute(owner).await.unwrap();
    }
    let ((access, iv), (refresh, nonce)) =
        (key().seal("first").unwrap(), key().seal("old").unwrap());
    sqlx::query(
        "WITH a AS (INSERT INTO integration_accounts(id,user_id,provider_slug,external_account_id,status,scopes,created_at,updated_at)
           VALUES($1::uuid,'me','spotify','me','connected','{user-library-read}',$2,$2) RETURNING id),
         s AS (INSERT INTO integration_sync_state(account_id,mode,created_at,updated_at) SELECT id,'polling',$2,$2 FROM a),
         f AS (INSERT INTO spotify_feed_settings(account_id,enabled_at) SELECT id,$2 AT TIME ZONE 'UTC'-interval '1 day' FROM a)
         INSERT INTO integration_credentials(account_id,kind,access_token_enc,access_token_iv,refresh_token_enc,refresh_token_iv,expires_at,created_at,updated_at)
           SELECT id,'oauth',$3,$4,$5,$6,$2+interval '1 hour',$2,$2 FROM a",
    )
    .bind(ACCOUNT)
    .bind(start.naive_utc())
    .bind(access)
    .bind(iv)
    .bind(refresh)
    .bind(nonce)
    .execute(owner)
    .await
    .unwrap();
    sqlx::raw_sql(scenario.setup).execute(owner).await.unwrap();
    *service.0.lock().unwrap() = Some(Running {
        start,
        answer: scenario.answer,
        job: 0,
        asked: vec![],
        before: HashMap::new(),
    });
    let mut lines = vec![format!("# {}", scenario.name)];
    let mut last = HashMap::new();
    for (number, (job, before)) in scenario.jobs.iter().enumerate() {
        if matches!(job, Job::Link) {
            if !before.is_empty() {
                ticket(owner, before).await;
            }
        } else {
            sqlx::raw_sql(before).execute(owner).await.unwrap();
        }
        {
            let mut service = service.0.lock().unwrap();
            let running = service.as_mut().unwrap();
            running.job = number;
            running.before.clear();
        }
        let result = match job {
            Job::Poll => kamille_music::poll(worker).await,
            Job::PollBeside => {
                let other = "SELECT FROM integration_accounts WHERE user_id='twin' FOR UPDATE";
                let other = hold(owner, other).await;
                let result = kamille_music::poll(worker).await;
                other.close().await.unwrap();
                result
            }
            Job::Drain => kamille_music::drain(worker).await.map(Value::from),
            Job::DrainWithoutKey => {
                let key = env::var(KEY).unwrap();
                // SAFETY: the test has one thread, and nothing else runs on it now.
                unsafe { env::remove_var(KEY) };
                let result = kamille_music::drain(worker).await.map(Value::from);
                unsafe { env::set_var(KEY, key) };
                result
            }
            Job::Link => kamille_music::drain_link(worker).await.map(Value::from),
        };
        let mut asked = {
            let mut service = service.0.lock().unwrap();
            json!(std::mem::take(&mut service.as_mut().unwrap().asked))
        };
        times.replace(&mut asked);
        let outcome: Vec<Value> =
            sqlx::query_scalar("DELETE FROM kamille_api_provider_jobs RETURNING outcome")
                .fetch_all(owner)
                .await
                .unwrap();
        let result = result.unwrap_or(json!("failed"));
        lines.push(format!("{job:?} returns {result}"));
        for ask in asked.as_array().unwrap() {
            lines.push(format!("  {ask}"));
        }
        lines.extend(outcome.iter().map(|outcome| format!("  outcome {outcome}")));
        lines.extend(rows(owner, &times, &mut last).await);
    }
    lines
}

#[tokio::test]
#[ignore = "needs the database of scripts/queue-maintenance.sh"]
async fn spotify_sync_answers() {
    let connect = async |name: &str| {
        let options = PgPoolOptions::new().max_connections(1);
        let options = options.after_connect(|db, _| {
            Box::pin(async move {
                let utc = sqlx::query("SET timezone='UTC'")
                    .persistent(false)
                    .execute(db)
                    .await;
                utc.map(|_| ())
            })
        });
        options.connect(&env::var(name).unwrap()).await.unwrap()
    };
    let owner = connect("JOBS_OWNER_URL").await;
    let worker = connect("JOBS_WORKER_URL").await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    kamille_platform::outside::stand_in_at(listener.local_addr().unwrap());
    let service: Service = (Arc::default(), owner.clone());
    let app = Router::new().fallback(spotify).with_state(service.clone());
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let insights = env::var("SPOTIFY_INSIGHTS").as_deref() != Ok("off");
    let scenarios = if insights { SCENARIOS } else { &SCENARIOS[..4] };
    let mut answers = vec![];
    for scenario in scenarios {
        answers.extend(play(&owner, &worker, &service, scenario).await);
    }
    server.abort();
    // Behind a transaction pooler the next statement may come to another connection.
    if env::var("DATABASE_PREPARED_STATEMENTS").as_deref() == Ok("off") {
        let kept = sqlx::raw_sql("SELECT statement FROM pg_prepared_statements");
        let kept = kept.fetch_all(&worker).await.unwrap();
        let kept: Vec<String> = kept.iter().map(|row| row.get(0)).collect();
        assert!(kept.is_empty(), "these stay prepared: {kept:#?}");
    }

    let found = answers.join("\n") + "\n";
    let (name, expected) = if insights {
        ("with-insights.txt", include_str!("jobs/with-insights.txt"))
    } else {
        (
            "without-insights.txt",
            include_str!("jobs/without-insights.txt"),
        )
    };
    if found != expected {
        let file = format!("{}/{name}", env!("CARGO_TARGET_TMPDIR"));
        std::fs::write(&file, &found).unwrap();
        panic!(
            "The jobs ask or leave something else. Compare {file} with tests/jobs/{name}.\n{}",
            kamille_platform::stored::difference(expected, &found)
        );
    }
}
