-- The calculation/retry protocol must not consume the operation or commit
-- partial edits when the caller goes away or the next date is stale.
BEGIN;
SET LOCAL ROLE kamille_api_writer;
DO $test$
DECLARE
  actor CONSTANT text:='auth-parity';
  task uuid;
  child uuid;
  op uuid:=gen_random_uuid();
  reply jsonb;
  retry jsonb:='{"next":{"date":"2027-02-28","time":null},"baseVersion":1}';
BEGIN
  reply:=public.kamille_api_local_task(actor,gen_random_uuid(),'create',NULL,
    '{"content":"Monthly","due":{"date":"2027-01-31","string":"monthly","repeat":{"anchorDay":31,"until":null}}}');
  task:=(reply#>>'{body,task,id}')::uuid;
  ASSERT task IS NOT NULL AND reply#>>'{body,task,due,isRecurring}'='true';
  reply:=public.kamille_api_local_task(actor,gen_random_uuid(),'create',NULL,
    jsonb_build_object('content','Prepare','parentTaskId',task));
  child:=(reply#>>'{body,task,id}')::uuid;
  PERFORM public.kamille_api_local_task(actor,gen_random_uuid(),'close',child,'{}');
  reply:=public.kamille_api_local_task(actor,op,'edit',task,'{"content":"ignored","checked":true}');
  ASSERT reply#>>'{calculate,state,anchorDay}'='31' AND reply#>>'{calculate,version}'='1';
  reply:=public.kamille_api_local_task(actor,gen_random_uuid(),'edit',task,'{"priority":2}');
  ASSERT reply#>>'{body,task,content}'='Monthly' AND reply#>>'{body,task,version}'='2';
  reply:=public.kamille_api_local_task(actor,gen_random_uuid(),'close',task,retry);
  ASSERT reply->>'code'='version_conflict';
  reply:=public.kamille_api_local_task(actor,op,'close',task,retry||'{"baseVersion":2}'::jsonb);
  ASSERT reply#>>'{body,task,subtasks,done}'='0' AND reply#>>'{body,task,subtasks,total}'='1'
    AND reply#>>'{body,completion,due,date}'='2027-01-31' AND reply#>>'{body,completion,nextDue,date}'='2027-02-28';
  reply:=public.kamille_api_local_task('auth-linked',gen_random_uuid(),'close',task,'{}');
  ASSERT reply->>'code'='not_found';
END;
$test$;
ROLLBACK;
