-- Uses the linked Todoist fixture. Roll back so HTTP still sees one comment.
BEGIN;
SET LOCAL ROLE kamille_api_writer;
DO $test$
DECLARE
    actor CONSTANT text:='auth-linked';
    task CONSTANT uuid:='30000000-0000-4000-8000-000000000003';
    key uuid:=gen_random_uuid();
    digest text:=repeat('a',64);
    snapshot jsonb;
    post jsonb;
    answer jsonb;
    added uuid;
    foreign_id uuid;
BEGIN
    snapshot:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'read','{}',NULL,NULL);
    ASSERT jsonb_array_length(snapshot->'items')=1 AND snapshot->>'task'='remote-1';
    ASSERT (public.kamille_api_task_thread('auth-parity',gen_random_uuid(),task,NULL,'read','{}',NULL,NULL)->>'code')='task_not_found';
    post:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'add','{}',key,digest);
    post:=post||'{"note":{"id":"note-2","task":"another","content":"Hello","at":"2026-02-01T00:00:00Z"}}'::jsonb;
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'add',post,key,digest)->>'code'='comment_not_found';
    post:=jsonb_set(post,'{note,task}','"remote-1"');
    answer:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'add',post,key,digest);
    added:=(answer#>>'{items,0,id}')::uuid;
    ASSERT added IS NOT NULL AND answer#>>'{items,0,content}'='Hello';
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'add','{}',key,digest)->>'replayed'='true';
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'add','{}',key,repeat('b',64))->>'code'='idempotency_key_reused';
    answer:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'read',snapshot||'{"notes":[]}'::jsonb,NULL,NULL);
    ASSERT answer->>'stale'='true' AND jsonb_array_length(answer->'items')=2;
    post:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,added,'edit','{}',NULL,NULL);
    ASSERT post->>'remote'='note-2';
    post:=post||'{"note":{"id":"note-2","task":"remote-1","content":"Edited","at":"2026-02-01T00:00:00Z"}}'::jsonb;
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,added,'edit',post,NULL,NULL)#>>'{items,0,content}'='Edited';
    key:=gen_random_uuid();
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,added,'delete',post,key,digest)->>'replayed'='false';
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,added,'delete','{}',key,digest)->>'replayed'='true';
    snapshot:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'read','{}',NULL,NULL);
    answer:=public.kamille_api_task_thread(actor,gen_random_uuid(),task,NULL,'read',snapshot||
        '{"notes":[{"id":"other","author":"someone-else","task":"remote-1","content":"Other"}]}'::jsonb,NULL,NULL);
    ASSERT jsonb_array_length(answer->'items')=1 AND answer#>>'{items,0,mine}'='false';
    foreign_id:=(answer#>>'{items,0,id}')::uuid;
    ASSERT public.kamille_api_task_thread(actor,gen_random_uuid(),task,foreign_id,'delete','{}',NULL,NULL)->>'code'='not_mine';
    answer:=public.kamille_api_task_sync_page(actor,gen_random_uuid(),'{}',1);
    ASSERT answer->>'reset'='true' AND jsonb_array_length(answer->'refs')=2;
    ASSERT answer#>>'{refs,0,comment,id}'=foreign_id::text AND answer#>>'{refs,0,comment,taskId}'=task::text;
    snapshot:=jsonb_build_object('run',answer->'run','at',answer->'at','snapshot',NULL,'kind','comment','id',foreign_id);
    answer:=public.kamille_api_task_sync_page(actor,gen_random_uuid(),snapshot,500);
    ASSERT answer->>'reset'='false' AND NOT EXISTS(SELECT FROM jsonb_array_elements(answer->'refs') x WHERE x->>'kind'='comment');
    answer:=public.kamille_api_task_sync_page('auth-parity',gen_random_uuid(),'{}',500);
    ASSERT NOT EXISTS(SELECT FROM jsonb_array_elements(answer->'refs') x WHERE x->>'key' IN (foreign_id::text,task::text));
END;
$test$;
ROLLBACK;
