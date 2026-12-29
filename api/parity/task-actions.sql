BEGIN;
SET LOCAL ROLE kamille_api_writer;
DO $test$
DECLARE
  actor CONSTANT text:='auth-parity';
  root uuid;
  child uuid;
  other uuid;
  duplicate uuid;
  result jsonb;
  completion uuid;
  command jsonb;
BEGIN
  root:=(public.kamille_api_local_task(actor,gen_random_uuid(),'create',NULL,
    '{"content":"Original","due":{"date":"2026-03-30","string":"monthly","repeat":{"anchorDay":30,"until":null}}}')#>>'{body,task,id}')::uuid;
  child:=(public.kamille_api_local_task(actor,gen_random_uuid(),'create',NULL,
    jsonb_build_object('content','A child','parentTaskId',root))#>>'{body,task,id}')::uuid;
  other:=(public.kamille_api_local_task('auth-linked',gen_random_uuid(),'create',NULL,
    '{"content":"Other"}')#>>'{body,task,id}')::uuid;
  ASSERT root IS NOT NULL AND child IS NOT NULL AND other IS NOT NULL;
  command:=jsonb_build_object('taskIds',ARRAY[root,child,other],'action','duplicate','clientRequestId','bulk-tree');
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,command);
  ASSERT result->>'done'='2' AND result->>'skipped'='1' AND result->>'failed'='0';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'duplicate',root,
    jsonb_build_object('clientRequestId','bulk-tree:'||root::text));
  ASSERT result->>'created'='false' AND result#>>'{task,subtasks,total}'='1';
  duplicate:=(result#>>'{task,id}')::uuid;
  ASSERT duplicate<>root;
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'reorder',NULL,
    jsonb_build_object('taskIds',ARRAY[child,root]));
  ASSERT result->>'code'='mixed';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'reorder',NULL,
    jsonb_build_object('taskIds',ARRAY[duplicate,root]));
  ASSERT result#>>'{tasks,0,id}'=duplicate::text;
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,
    jsonb_build_object('taskIds',ARRAY[root,child],'action','labels','addLabels',ARRAY['Focus','focus']));
  ASSERT result->>'done'='2';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,
    jsonb_build_object('taskIds',ARRAY[root,child],'action','labels','addLabels',ARRAY['FOCUS']));
  ASSERT result->>'skipped'='2';
  command:=jsonb_build_object('taskIds',ARRAY[root,child],'action','complete');
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,command);
  ASSERT result->'calculate'->(root::text)->>'date'='2026-03-30';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,
    command||jsonb_build_object('rules',jsonb_build_object(root,'{"date":"2026-04-30","time":null}'::jsonb)));
  completion:=(result#>>'{completionIds,0}')::uuid;
  ASSERT result->>'done'='2' AND completion IS NOT NULL;
  result:=public.kamille_api_task_actions('auth-linked',gen_random_uuid(),'undo',completion,'{}');
  ASSERT result->>'code'='completion_not_found';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'undo',completion,'{}');
  ASSERT result#>>'{task,due,date}'='2026-03-30';
  result:=public.kamille_api_task_actions(actor,gen_random_uuid(),'bulk',NULL,
    jsonb_build_object('taskIds',ARRAY[child,duplicate],'action','move','projectId',gen_random_uuid()));
  ASSERT result->>'subtasksKept'='1' AND result->>'failed'='1' AND result#>>'{firstError,code}'='project_not_found';
END;
$test$;
ROLLBACK;
