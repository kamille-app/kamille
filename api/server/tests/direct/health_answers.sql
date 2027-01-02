-- Five accounts for health_answers.rs: one with everything, one whose connections ended,
-- one with nothing, a friend of the first and a stranger. No other test uses or changes
-- them. The third digit of an id says whose it is, and every text of the first account has
-- the word Full, so that an answer to anybody else shows at once if it has any of it.
-- Days are fixed, in a winter with a change of the clocks. Times near now have a whole
-- number of minutes to the time of the newest batch from the phone. That one is at a part
-- of a minute which no fixed time has.
SET timezone='UTC';
INSERT INTO public."user"(id,name,username,email,email_verified,created_at,updated_at)
SELECT 'health-'||n,'Name of '||n,'health_'||n,'health-'||n||'@example.test',true,now(),now()
FROM unnest(ARRAY['full','ended','empty','friend','stranger']) n;
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT u.id,u.id,u.id,'credential',a.password,now(),now()
FROM public."user" u CROSS JOIN public.account a WHERE a.id='auth-parity' AND u.id LIKE 'health-%';
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
 VALUES('health-full','health-friend',now(),now()),('health-friend','health-full',now(),now());
-- From 10:00 UTC on, it is already tomorrow where the second account lives. Its zone is the same
-- at every hour, because the answers name it and count times from it.
INSERT INTO public.user_preferences(user_id,preferences,fitness_weight_unit,fitness_distance_unit,created_at,updated_at) VALUES
 ('health-full','{"timezone":"America/New_York","kept":"Full"}','kg','km','2025-01-01','2025-01-01'),
 ('health-ended','{"timezone":"Pacific/Kiritimati"}','kg','km','2025-01-01','2025-01-01'),
 ('health-friend','{"timezone":"Europe/Oslo"}','lbs','mi','2025-01-01','2025-01-01');

CREATE TEMP TABLE health AS SELECT date_trunc('minute',now())-interval '1 hour'+interval '7.123 seconds' AS newest;
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,scopes,last_synced_at,last_error,created_at,updated_at)
SELECT a.id::uuid,a.person,a.slug,a.status,'{}',h.newest-a.ago,a.error,now(),now() FROM health h CROSS JOIN (VALUES
 ('b5110000-0000-4000-8000-000000000001','health-full','whoop','connected',interval '30 minutes',NULL),
 ('b5110000-0000-4000-8000-000000000002','health-full','google-calendar','connected','31 minutes',NULL),
 ('b5210000-0000-4000-8000-000000000001','health-ended','whoop','error','3 days','Full of never-return'),
 ('b5210000-0000-4000-8000-000000000002','health-ended','google-calendar','error','4 days','never-return'),
 ('b5410000-0000-4000-8000-000000000001','health-friend','whoop','connected','32 minutes',NULL),
 ('b5510000-0000-4000-8000-000000000001','health-stranger','whoop','connected','33 minutes',NULL)
) a(id,person,slug,status,ago,error);
INSERT INTO public.integration_sync_state(account_id,last_status,created_at,updated_at)
 SELECT id,CASE status WHEN 'error' THEN 'error' ELSE 'ok' END,now(),now() FROM public.integration_accounts WHERE user_id LIKE 'health-%';
-- The sync of the friend goes on at the moment.
INSERT INTO public.integration_sync_runs(id,account_id,started_at,status,trigger,created_at,updated_at)
 VALUES('b5410000-0000-4000-8000-000000000002','b5410000-0000-4000-8000-000000000001',now(),'running','scheduled',now(),now());

-- WHOOP. Plain days first: more than one page of the website, and every value of its own.
INSERT INTO public.whoop_cycles(id,user_id,external_id,start_time,end_time,timezone_offset,local_date,strain_state,strain,kilojoule,
 avg_hr,max_hr,step_count,sleep_state,sleep_start,sleep_end,performance,consistency,efficiency,respiratory_rate,in_bed_milli,awake_milli,
 light_milli,slow_wave_milli,rem_milli,no_data_milli,disturbance_count,sleep_cycle_count,recovery_state,recovery_score,resting_hr,hrv_rmssd,
 spo2,skin_temp_c,user_calibrating,created_at,updated_at)
SELECT ('b5120000-0000-4000-8000-0000000001'||to_char(n,'FM00'))::uuid,'health-full','plain-'||n,d+time '04:10',d+interval '28 hours','-05:00',d::date,
 'SCORED',5+n/8.0,7000+n*11.5,60+n,140+n,3000+n*100,'SCORED',d+time '04:20',d+time '12:20',70+n,60+n/2.0,90+n/10.0,14+n/100.0,
 28800000+n*1000,1800000+n*700,14400000+n*900,5400000+n*800,7200000+n*600,n*100,n,3,'SCORED',40+n,50+n,45+n/3.0,95+n/20.0,33+n/25.0,false,now(),now()
FROM generate_series(1,26) n CROSS JOIN LATERAL (SELECT timestamp '2025-01-10'+n*interval '1 day' AS d) x;
INSERT INTO public.whoop_cycles(id,user_id,external_id,start_time,end_time,timezone_offset,local_date,strain_state,strain,kilojoule,avg_hr,max_hr,step_count,
 sleep_state,sleep_start,sleep_end,performance,consistency,efficiency,respiratory_rate,in_bed_milli,awake_milli,light_milli,slow_wave_milli,rem_milli,
 no_data_milli,disturbance_count,sleep_cycle_count,sleep_needed,recovery_state,recovery_score,resting_hr,hrv_rmssd,spo2,skin_temp_c,user_calibrating,naps,workouts,created_at,updated_at)
SELECT c.id::uuid,c.person,c.ext,c.started,c.ended,c.zone,c.day,c.state,c.strain,c.kj,c.avg,c.max,c.steps,c.sleep,c.slept,c.woke,c.perf,c.cons,c.eff,c.resp,
 c.bed,c.awake,c.light,c.deep,c.rem,c.nodata,c.disturbed,c.sleeps,c.needed::jsonb,c.rec,c.score,c.rhr,c.hrv,c.spo2,c.skin,c.cal,c.naps::jsonb,c.workouts::jsonb,now(),now()
FROM (VALUES
 -- Everything, with two naps and workouts in the wrong order. Halves, to be rounded.
 ('b5120000-0000-4000-8000-000000000001','health-full','whole',timestamp '2025-02-17 03:40',timestamp '2025-02-18 04:00','-05:00',date '2025-02-17',
  'SCORED',14.1255,9999.125,71,171,12345,'SCORED',timestamp '2025-02-17 03:55',timestamp '2025-02-17 11:45',88.25,71.45,93.65,15.25,
  28230500,1830400,14430500,5430500,7230500,30500,7,4,'{"baseline_milli":27000000,"need_from_sleep_debt_milli":1830000,"need_from_recent_strain_milli":90000,"need_from_recent_nap_milli":-630000}',
  'SCORED',66,52,61.25,96.25,33.335,false,
  '[{"id":"nap-2","start":"2025-02-17T21:00:00Z","end":"2025-02-17T21:30:00Z","scoreState":"SCORED","performance":31.25},{"id":"nap-1","start":"2025-02-17T18:00:00Z","end":null,"scoreState":"PENDING_SCORE"},{"id":"nap-3","start":""}]',
  '[{"id":"w-2","sportName":"Full rowing","start":"2025-02-17T22:00:00Z","end":"2025-02-17T22:45:00Z","scoreState":"SCORED","strain":9.125,"averageHeartRate":130.5,"maxHeartRate":166,"kilojoule":1046.0005,"distanceMeter":5012.25,"private":"never-return"},{"id":"w-1","start":"2025-02-17T08:00:00-05:00","end":"2025-02-17T08:30:00-05:00","strain":"3.335","sportName":""},{"id":"w-3","start":"2025-02-17","sportName":"Full walking","strain":null},{"id":"w-4","start":"soon","sportName":"Full waiting"},{"start":"2025-02-17T23:00:00Z","sportName":"Full without an id"}]'),
 -- One day with three cycles: the last one has no value, and the one before it counts.
 ('b5120000-0000-4000-8000-000000000002','health-full','early','2025-02-18 04:00','2025-02-18 14:00','-05:00','2025-02-18','SCORED',4.5,4184,60,120,500,
  'SCORED','2025-02-18 04:10','2025-02-18 11:00',50,51,52,14,25200000,600000,NULL,NULL,NULL,NULL,2,3,NULL,'SCORED',31,61,31.5,NULL,NULL,true,'[]','[]'),
 ('b5120000-0000-4000-8000-000000000003','health-full','middle','2025-02-18 14:00','2025-02-18 20:00','-05:00','2025-02-18','SCORED',7.75,8368,62,122,700,
  NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'UNSCORABLE',NULL,NULL,NULL,NULL,NULL,NULL,'[]','[]'),
 ('b5120000-0000-4000-8000-000000000004','health-full','late','2025-02-18 20:00','2025-02-19 04:00','-05:00','2025-02-18','PENDING_SCORE',NULL,NULL,NULL,NULL,NULL,
  'PENDING_SCORE','2025-02-18 20:10',NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'PENDING_SCORE',NULL,NULL,NULL,NULL,NULL,NULL,'[]','[]'),
 -- Numbers that are none, below zero, or more awake than in bed.
 ('b5120000-0000-4000-8000-000000000005','health-full','odd','2025-02-20 04:00','2025-02-21 04:00','+05:30','2025-02-20','SCORED','NaN','NaN',NULL,NULL,-1,
  'SCORED','2025-02-20 04:10','2025-02-20 10:00',-1,'NaN','NaN',NULL,1800000,2400000,0,0,0,NULL,NULL,NULL,'[]','SCORED',0,NULL,'NaN','NaN','NaN',NULL,'{}','{}'),
 -- It still goes on, and the clocks change meanwhile.
 ('b5120000-0000-4000-8000-000000000006','health-full','open','2025-03-09 05:30',NULL,'-04:00','2025-03-09','SCORED',0.125,-4,55,99,0,
  'SCORED','2025-03-09 05:40','2025-03-09 13:00',100,99.95,99.95,13.05,90000,NULL,30000,30000,30500,NULL,0,1,'{"baseline_milli":60000}','SCORED',99,41,120.05,99.5,31.005,false,'[]',
  '[{"id":"w-5","sportName":"Full cycling","start":"2025-03-09T14:00:00.5Z","end":"later","strain":21}]'),
 -- The connection ended, and its days stay.
 ('b5220000-0000-4000-8000-000000000001','health-ended','old','2025-02-17 05:00','2025-02-18 05:00','+01:00','2025-02-17','SCORED',8.5,8000,65,150,4000,
  'SCORED','2025-02-17 05:10','2025-02-17 12:00',77,78,79,16,25200000,1200000,12000000,6000000,6000000,0,4,4,NULL,'SCORED',58,57,48.5,95,34,false,'[]','[{"id":"e-1","sportName":"Ended walk","start":"2025-02-17T14:00:00Z"}]'),
 -- The day of the friend on which the first account was running. It is not for that run.
 ('b5420000-0000-4000-8000-000000000001','health-friend','friend','2025-02-18 05:00','2025-02-19 05:00','+01:00','2025-02-18','SCORED',4.5,4000,64,154,4400,
  'SCORED','2025-02-18 05:10','2025-02-18 11:10',44,45,46,14,21600000,1200000,10000000,5000000,5400000,0,4,4,NULL,'SCORED',24,54,24.5,94,34,false,'[]','[]'),
 -- Two cycles that began together, and workouts with something unknown in each field or
 -- without a time at which they began.
 ('b5520000-0000-4000-8000-000000000001','health-stranger','tie-1','2025-02-17 05:00','2025-02-18 05:00','+00:00','2025-02-17','SCORED',6.5,6000,66,156,6600,
  NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'SCORED',46,56,36.5,NULL,NULL,NULL,'[]','[]'),
 ('b5520000-0000-4000-8000-000000000002','health-stranger','tie-2','2025-02-17 05:00','2025-02-18 05:00','+00:00','2025-02-17','SCORED',7.5,7000,67,157,7700,
  NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'SCORED',47,57,37.5,NULL,NULL,NULL,'[]','[]'),
 ('b5520000-0000-4000-8000-000000000003','health-stranger','nested','2025-02-19 05:00','2025-02-20 05:00','+00:00','2025-02-19','SCORED',3.5,3000,63,153,3300,
  NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,NULL,'SCORED',43,53,33.5,NULL,NULL,NULL,'[]','[{"id":"s-1","sportName":{"name":"Stranger swim"},"start":"2025-02-19T10:00:00Z"},{"id":"s-2","sportName":"Stranger rowing","start":"2025-02-19T11:00:00Z","end":["never-return"],"strain":{"value":"never-return"}},{"id":"s-3","sportName":"Stranger waiting","start":{"at":"never-return"}},{"id":["s-4"],"sportName":"Stranger cycling","start":"2025-02-19T12:00:00Z","end":"2025-02-19T13:00:00Z","strain":5.5},{"id":"s-5","sportName":"Stranger missing"},{"id":"s-6","sportName":"Stranger null","start":null},{"id":"s-7","sportName":"Stranger empty","start":""},{"id":"s-8","sportName":"Stranger number","start":1739962800},{"id":"s-9","sportName":"Stranger words","start":"at noon"},{"id":"s-10","sportName":"","start":"2025-02-19"}]')
) c(id,person,ext,started,ended,zone,day,state,strain,kj,avg,max,steps,sleep,slept,woke,perf,cons,eff,resp,bed,awake,light,deep,rem,nodata,disturbed,sleeps,needed,
 rec,score,rhr,hrv,spo2,skin,cal,naps,workouts);

-- Workouts beside which other pages show the WHOOP day. In New York the first one is on
-- the 17th, and in UTC on the 18th. Friends may see them, without that day.
INSERT INTO public.activities(id,user_id,source,sport,title,start_time,end_time,duration_sec,visibility,created_at,updated_at) VALUES
 ('b5170000-0000-4000-8000-000000000001','health-full','manual','run','Late run','2025-02-18 03:30','2025-02-18 04:00',1800,'followers',now(),now()),
 ('b5170000-0000-4000-8000-000000000002','health-full','manual','strength','Lift','2025-02-20 15:00','2025-02-20 16:00',3600,'followers',now(),now()),
 ('b5170000-0000-4000-8000-000000000003','health-full','manual','walk','Walk without a day','2025-02-25 15:00','2025-02-25 16:00',3600,'followers',now(),now()),
 -- On the day with three cycles.
 ('b5170000-0000-4000-8000-000000000004','health-full','manual','walk','Walk of three','2025-02-18 16:00','2025-02-18 17:00',3600,'followers',now(),now());

-- Photos. None of them exists in a bucket, their links are only signed.
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,is_public,source,status,s3_uri,http_url,deleted_at,created_at,updated_at)
SELECT ('b5'||f.person||'60000-0000-4000-8000-00000000000'||f.n)::uuid,f.owner,'images','auto','health/'||f.owner||'/'||f.n||'.jpg','app/images/progress',f.n||'.jpg',f.type,1000+f.n,
 false,'user_upload',f.status,'s3://images/health/'||f.owner||'/'||f.n,'https://unused.example/health-'||f.owner||'-'||f.n,f.gone,now(),now()
FROM (VALUES (1,'health-full',1,'image/jpeg','verified',NULL::timestamp),(1,'health-full',2,'image/png','verified',NULL),(1,'health-full',3,'image/jpeg','verified',now()),
 (1,'health-full',4,'image/jpeg','verified',NULL),(1,'health-full',5,'image/jpeg','failed',NULL),(1,'health-full',6,'text/plain','verified',NULL),(1,'health-full',7,'image/jpeg','verified',NULL),(1,'health-full',8,'image/jpeg','verified',NULL),
 (4,'health-friend',4,'image/jpeg','verified',NULL),(4,'health-friend',5,'image/jpeg','failed',NULL),(4,'health-friend',7,'image/jpeg','verified',NULL)) f(person,owner,n,type,status,gone);
INSERT INTO public.storage_file_variants(file_id,variant,bucket,region,key,content_type,size_bytes,s3_uri,http_url,created_at,updated_at)
 VALUES('b5160000-0000-4000-8000-000000000001','medium','images','auto','health/health-full/1-medium.jpg','image/jpeg',100,'s3://images/health/full-medium','https://unused.example/health-full-medium',now(),now());

-- Check-ins. Three have one time, so a cursor has to name one of them. One is deleted.
INSERT INTO public.fitness_progress_entries(id,user_id,recorded_at,notes,origin,provider_slug,external_id,provider_data,deleted_at,created_at,updated_at)
SELECT ('b5'||e.person||'30000-0000-4000-8000-0000000000'||to_char(e.n,'FM00'))::uuid,e.owner,e.at,e.notes,e.origin,e.slug,e.slug||e.n,jsonb_build_object('private','never-return'),
 CASE WHEN e.gone THEN e.made END,e.made,e.made FROM (VALUES
 (1,'health-full',1,timestamp '2025-01-05 12:00','Full first',NULL,NULL,false,timestamp '2025-01-05 12:30'),
 (1,'health-full',2,'2025-01-12 12:00',NULL,'kamille',NULL,false,'2025-01-12 12:30'),
 (1,'health-full',3,'2025-01-12 15:00','Full correction','kamille',NULL,false,'2025-01-12 12:31'),
 (1,'health-full',4,'2025-01-12 18:00',NULL,'hevy','hevy',false,'2025-01-12 12:32'),
 (1,'health-full',5,'2025-01-20 12:00','Full at one time','kamille',NULL,false,'2025-01-20 12:00'),
 (1,'health-full',6,'2025-01-20 12:00',NULL,'whoop','whoop',false,'2025-01-20 12:01'),
 (1,'health-full',7,'2025-01-20 12:00','Full of photos','kamille',NULL,false,'2025-01-20 12:02'),
 (1,'health-full',8,'2025-02-01 12:00','Full and deleted','kamille',NULL,true,'2025-02-01 12:00'),
 (1,'health-full',9,'2025-02-02 12:00','Full of lengths','kamille',NULL,false,'2025-02-02 12:00'),
 (1,'health-full',10,'2025-02-03 12:00',NULL,'kamille',NULL,false,'2025-02-03 12:00'),
 (1,'health-full',11,'2025-02-20 12:00','Full later','kamille',NULL,false,'2025-02-20 12:00'),
 (1,'health-full',12,'2024-12-20 12:00',NULL,'whoop','whoop',false,'2024-12-20 12:00'),
 -- An import on the day of a weight that the person wrote down, which comes before it.
 (1,'health-full',13,'2025-01-12 10:00',NULL,'whoop','whoop',false,'2025-01-12 13:00'),
 (2,'health-ended',1,'2025-01-10 12:00',NULL,NULL,'hevy',false,'2025-01-10 12:00'),
 (4,'health-friend',1,'2025-01-11 12:00','Friend in pounds','kamille',NULL,false,'2025-01-11 12:00'),
 (4,'health-friend',2,'2025-01-18 12:00',NULL,'kamille',NULL,false,'2025-01-18 12:00'),
 (5,'health-stranger',1,'2025-01-13 12:00','Stranger alone',NULL,NULL,false,'2025-01-13 12:00')
) e(person,owner,n,at,notes,origin,slug,gone,made);
-- Those of one check-in are in the order in which they came, and two came together.
INSERT INTO public.fitness_progress_measurements(id,entry_id,name,kind,value,unit,created_at)
SELECT ('b5'||m.person||'40000-0000-4000-8000-00000000'||to_char(m.entry,'FM00')||to_char(m.n,'FM00'))::uuid,
 ('b5'||m.person||'30000-0000-4000-8000-0000000000'||to_char(m.entry,'FM00'))::uuid,m.name,m.kind,m.value,m.unit,timestamp '2025-01-01'+m.at*interval '1 second' FROM (VALUES
 (1,1,1,1,'Weight','weight',80.25,'kg'),(1,2,1,1,'Weight','weight',79.50,'kg'),(1,3,1,1,' WEIGHT ','weight',79.00,'kg'),(1,4,1,1,'Weight','weight',90.00,'kg'),
 (1,5,1,2,'Waist','length',82.55,'cm'),(1,5,2,1,'Body fat','custom',18.75,'%'),(1,6,1,1,'Height','length',180.00,'cm'),(1,6,2,2,'Max heart rate','custom',190.00,'bpm'),
 (1,7,2,1,'Chest','length',100.05,'cm'),(1,7,1,1,'Hips','length',99.25,'cm'),(1,8,1,1,'Weight','weight',10.00,'kg'),(1,9,1,1,'Ärmel','length',60.00,'cm'),
 (1,9,2,2,'Zeh','length',5.00,'cm'),(1,9,3,3,'Arm','length',35.15,'cm'),(1,9,4,4,'waist','length',81.00,'cm'),(1,10,1,1,'Weight','weight',78.00,'kg'),(1,10,2,2,'Lean mass','weight',60.00,'kg'),
 (1,11,1,1,'Weight','weight',77.25,'kg'),(1,12,1,1,'Weight','weight',85.00,'kg'),(1,13,1,1,'Weight','weight',95.00,'kg'),(2,1,1,1,'Weight','weight',66.66,'kg'),
 (4,1,1,1,'Weight','weight',70.25,'kg'),(4,1,2,2,'Waist','length',76.20,'cm'),(4,1,3,3,'Mood','custom',7.25,'of 10'),(4,2,1,1,'Weight','weight',70.00,'kg'),(5,1,1,1,'Weight','weight',55.55,'kg')
) m(person,entry,n,at,name,kind,value,unit);
INSERT INTO public.fitness_progress_photos(id,entry_id,file_id,order_index,created_at) VALUES
 ('b5150000-0000-4000-8000-000000000001','b5130000-0000-4000-8000-000000000007','b5160000-0000-4000-8000-000000000001',1,'2025-01-20'),
 ('b5150000-0000-4000-8000-000000000002','b5130000-0000-4000-8000-000000000007','b5160000-0000-4000-8000-000000000002',0,'2025-01-20'),
 ('b5150000-0000-4000-8000-000000000003','b5130000-0000-4000-8000-000000000007','b5160000-0000-4000-8000-000000000003',2,'2025-01-20');

-- The place changed on February 10, and before the first one that one counts. The friend
-- lives where the first account lived, so both read the same days. No day is missing
-- but one. Of the last two, one is a forecast that is fresh for a long time, and one is old.
INSERT INTO public.weather_locations(id,user_id,effective_from,name,latitude_tenths,longitude_tenths,created_at,updated_at) VALUES
 ('b5180000-0000-4000-8000-000000000001','health-full','2025-01-15','Full Hill',604,53,'2025-01-01','2025-01-01'),
 ('b5180000-0000-4000-8000-000000000002','health-full','2025-02-10','Full Harbour',599,107,'2025-01-01','2025-01-01'),
 ('b5480000-0000-4000-8000-000000000001','health-friend','2025-01-01','Friend Bay',604,53,'2025-01-01','2025-01-01');
INSERT INTO public.weather_days(latitude_tenths,longitude_tenths,date,temperature_max_c,temperature_min_c,precipitation_mm,weather_code,final,fetched_at)
SELECT p.lat,p.lon,day::date,p.base+extract(day FROM day)/10,p.base-extract(day FROM day)/10,CASE WHEN extract(day FROM day)=9 THEN NULL ELSE 0.3 END,
 CASE WHEN extract(day FROM day)=9 THEN NULL ELSE p.base END,true,now()
FROM (VALUES(604,53,4),(599,107,-6)) p(lat,lon,base) CROSS JOIN generate_series(timestamp '2025-02-07','2025-02-13','1 day') day;
INSERT INTO public.weather_days(latitude_tenths,longitude_tenths,date,temperature_max_c,temperature_min_c,precipitation_mm,weather_code,final,fetched_at) VALUES
 (604,53,'2025-01-02',1.5,-1.5,2.25,61,true,now()),(599,107,'2025-02-14',0,-0.05,0,3,false,now()+interval '1 day'),
 (599,107,'2025-02-16',7,6,0,3,false,now()-interval '1 day');

-- The phone. One type comes in two units, and one has nothing left.
WITH c AS (INSERT INTO public.apple_health_connections(public_id,user_id,connected_at,last_batch_at)
 SELECT v.id::uuid,v.person,h.newest-v.since,h.newest-v.batch FROM health h CROSS JOIN (VALUES
  ('b5190000-0000-4000-8000-000000000001','health-full',interval '40 days',interval '0'),
  ('b5290000-0000-4000-8000-000000000001',NULL,'50 days','10 days'),
  ('b5490000-0000-4000-8000-000000000001','health-friend','2 days',NULL)) v(id,person,since,batch) RETURNING id,user_id)
INSERT INTO public.apple_health_streams(connection_id,key,kind,type,unit,source,sample_count,bytes)
SELECT c.id,gen_random_uuid(),'quantity',s.type,s.unit,'{"name":"never-return"}',s.n,s.bytes FROM c CROSS JOIN (VALUES
 ('StepCount','count',12,5000),('BodyMass','kg',3,700),('BodyMass','lb',4,900),('HeartRate','count/min',0,300)) s(type,unit,n,bytes) WHERE c.user_id='health-full';

-- The calendar, which only accounts with this flag can use.
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at)
 SELECT 'health-'||n,'google_calendar',now() FROM unnest(ARRAY['full','ended','friend']) n;
INSERT INTO public.calendar_sources(id,account_id,user_id,google_calendar_id,name,color,is_primary,access_role,selected,created_at,updated_at) VALUES
 ('b51a0000-0000-4000-8000-000000000001','b5110000-0000-4000-8000-000000000002','health-full','never-return-1','Full work','#112233',true,'owner',true,'2025-01-01','2025-01-01'),
 ('b51a0000-0000-4000-8000-000000000002','b5110000-0000-4000-8000-000000000002','health-full','never-return-2','full home',NULL,false,'reader',true,'2025-01-01','2025-01-01'),
 ('b51a0000-0000-4000-8000-000000000003','b5110000-0000-4000-8000-000000000002','health-full','never-return-3','Full Birthdays','#abcdef',false,'reader',false,'2025-01-01','2025-01-01'),
 ('b52a0000-0000-4000-8000-000000000001','b5210000-0000-4000-8000-000000000002','health-ended','never-return-4','Ended','#445566',true,'owner',true,'2025-01-01','2025-01-01');
INSERT INTO public.calendar_events(id,source_id,user_id,google_event_id,title,all_day,starts_at,ends_at,start_date,end_date,location,busy,status,response_status,html_link,created_at,updated_at)
SELECT ('b51b0000-0000-4000-8000-0000000000'||to_char(n,'FM00'))::uuid,('b51a0000-0000-4000-8000-00000000000'||source)::uuid,'health-full','never-return-'||n,title,
 first IS NOT NULL,starts,ends,first,last,place,busy,status,reply,link,'2025-01-01','2025-01-01' FROM (VALUES
 (1,1,'Full day',NULL::timestamptz,NULL::timestamptz,date '2025-03-08',date '2025-03-10','Full room',true,'confirmed','accepted','https://calendar.google.com/full'),
 (2,1,'Full before the clocks change','2025-03-09 05:30Z','2025-03-09 07:30Z',NULL,NULL,NULL,false,'tentative','needsAction',NULL),
 (3,2,NULL,'2025-03-09 03:00Z','2025-03-09 05:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (4,2,'Full and short','2025-03-09 05:00Z','2025-03-09 05:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (5,2,'Full b','2025-03-09 12:00Z','2025-03-09 13:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (6,1,'Full a','2025-03-09 12:00Z','2025-03-09 13:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (7,3,'Full birthday',NULL,NULL,'2025-03-09','2025-03-10',NULL,true,'confirmed',NULL,NULL),
 (8,1,'Full at the end','2025-03-10 03:59Z','2025-03-10 05:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (9,1,'Full after the day','2025-03-10 04:00Z','2025-03-10 05:00Z',NULL,NULL,NULL,true,'confirmed',NULL,NULL),
 (10,1,'Full the day before',NULL,NULL,'2025-03-08','2025-03-09',NULL,true,'confirmed',NULL,NULL)
) e(n,source,title,starts,ends,first,last,place,busy,status,reply,link);
INSERT INTO public.calendar_events(id,source_id,user_id,google_event_id,title,all_day,start_date,end_date,busy,status,created_at,updated_at)
 VALUES('b52b0000-0000-4000-8000-000000000001','b52a0000-0000-4000-8000-000000000001','health-ended','never-return','Ended day',true,'2025-03-09','2025-03-10',true,'confirmed','2025-01-01','2025-01-01');

-- What the changes leave in the database, for one account. Whether a place began today
-- depends on the zone, which is that of the account unless the request had another.
CREATE SCHEMA health_test;
GRANT USAGE ON SCHEMA health_test TO kamille_parity_auth;
CREATE FUNCTION health_test.rows(person text,zone text) RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path=pg_catalog SET timezone='UTC' AS $$
DECLARE place record; part jsonb; result jsonb:='{}';
BEGIN
 FOR place IN SELECT * FROM (VALUES
  ('weather_locations','user_id=$1'),
  ('fitness_progress_entries','user_id=$1'),
  ('fitness_progress_measurements','entry_id IN (SELECT id FROM public.fitness_progress_entries WHERE user_id=$1)'),
  ('fitness_progress_photos','entry_id IN (SELECT id FROM public.fitness_progress_entries WHERE user_id=$1)'),
  ('muse_measurement_requests','user_id=$1'),
  ('calendar_sources','user_id=$1'),('calendar_events','user_id=$1'),
  ('apple_health_connections','user_id=$1'),
  ('apple_health_streams','connection_id IN (SELECT id FROM public.apple_health_connections WHERE user_id=$1)'),
  ('apple_health_samples','connection_id IN (SELECT id FROM public.apple_health_connections WHERE user_id=$1)'),
  ('storage_erasures','file_id IN (SELECT id FROM public.storage_files WHERE user_id=$1)'),
  ('user_preferences','user_id=$1')) t(name,mine) LOOP
  EXECUTE format('SELECT coalesce(jsonb_agg(jsonb_strip_nulls(to_jsonb(t)-ARRAY[''user_id'',''connection_id'',''stream_id'',''key'']-CASE WHEN %L IN (''user_preferences'',''apple_health_connections'',''apple_health_streams'') THEN ''id'' ELSE ''none'' END)),''[]'') FROM public.%I t WHERE %s',place.name,place.name,place.mine)
   INTO part USING person;
  IF place.name='weather_locations' THEN
   SELECT coalesce(jsonb_agg(row||jsonb_build_object('began_today',(row->>'effective_from')::date IN
     ((now() AT TIME ZONE day.zone)::date,((now()-interval '5 minutes') AT TIME ZONE day.zone)::date))),'[]') INTO part
    FROM jsonb_array_elements(part) row CROSS JOIN (SELECT coalesce(zone,
     (SELECT preferences->>'timezone' FROM public.user_preferences WHERE user_id=person),'UTC') AS zone) day;
  END IF;
  result:=result||jsonb_build_object(place.name,part);
 END LOOP;
 RETURN result;
END $$;
-- Answer the one request for a sync of the calendar in place of the worker.
CREATE FUNCTION health_test.calendar(answer text) RETURNS boolean LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 WITH done AS (UPDATE public.kamille_api_provider_jobs SET claimed=true,outcome=jsonb_build_object('result',answer)
  WHERE provider='google-calendar' AND operation='calendar' AND outcome IS NULL RETURNING 1) SELECT EXISTS(SELECT FROM done)
$$;
-- The last sync of WHOOP failed for this reason, or went well without one.
CREATE FUNCTION health_test.whoop_failed(person text,reason text) RETURNS void LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 UPDATE public.integration_sync_state SET last_status=CASE WHEN reason IS NULL THEN 'ok' ELSE 'error' END,last_error=reason
  WHERE account_id=(SELECT id FROM public.integration_accounts WHERE user_id=person AND provider_slug='whoop')
$$;
-- The empty account connects WHOOP, and not one sync goes well. Or it is as before.
CREATE FUNCTION health_test.whoop_without_days(there boolean) RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
BEGIN
 DELETE FROM public.integration_accounts WHERE user_id='health-empty' AND provider_slug='whoop';
 IF there THEN
  INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
   VALUES('b5310000-0000-4000-8000-000000000001','health-empty','whoop','connected',now(),now());
  INSERT INTO public.integration_sync_state(account_id,last_status,last_error,created_at,updated_at)
   VALUES('b5310000-0000-4000-8000-000000000001','error','HTTP 503',now(),now());
 END IF;
END $$;
-- Whether there is a reading of the day where the full account lives.
CREATE FUNCTION health_test.has_weather(day date) RETURNS boolean LANGUAGE sql SECURITY DEFINER SET search_path=pg_catalog AS $$
 SELECT EXISTS(SELECT FROM public.weather_days WHERE (latitude_tenths,longitude_tenths,date)=(604,53,day))
$$;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA health_test FROM PUBLIC;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA health_test TO kamille_parity_auth;
DROP TABLE health;
