SELECT jsonb_build_object('id',t.id,'title',t.content,
  'project',CASE WHEN p.id IS NOT NULL THEN jsonb_build_object('id',p.id,'name',p.name,'color',p.color) END,
  'via',e.value->>'event'='task:completed' AND EXISTS (
     SELECT 1 FROM task_completions c WHERE c.user_id=$1 AND c.task_id=tl.local_id AND c.source IN ('app','auto')
       AND c.completed_at BETWEEN (e.value->>'at')::timestamp - interval '10 minutes'
                           AND (e.value->>'at')::timestamp + interval '10 minutes'))
FROM jsonb_array_elements($2::jsonb) WITH ORDINALITY e(value,idx)
LEFT JOIN todoist_links tl ON tl.user_id=$1 AND tl.kind='task' AND tl.remote_id=e.value->>'task'
LEFT JOIN tasks t ON t.user_id=$1 AND t.id=tl.local_id AND t.deleted_at IS NULL
LEFT JOIN todoist_links pl ON pl.user_id=$1 AND pl.kind='project' AND pl.remote_id=e.value->>'project'
LEFT JOIN task_projects p ON p.user_id=$1 AND p.id=pl.local_id AND p.deleted_at IS NULL
ORDER BY e.idx
