-- Migrate child blocks into their parent page's properties.content as Slate JSON.
-- This converts the "one row per content block" model to "page content as single JSONB".

-- Step 1: Build Slate content arrays from child blocks and merge into page properties.
UPDATE blocks AS page
SET properties = page.properties || jsonb_build_object(
  'content',
  COALESCE(
    (
      SELECT jsonb_agg(
        CASE child.type
          WHEN 'heading' THEN jsonb_build_object(
            'type', 'h' || COALESCE((child.properties->>'level')::text, '1'),
            'children', COALESCE(
              (SELECT jsonb_agg(
                CASE
                  WHEN rt->>'type' = 'paragraph_break' THEN NULL
                  ELSE jsonb_build_object('text', COALESCE(rt->>'text', ''))
                END
              ) FROM jsonb_array_elements(child.properties->'rich_text') AS rt
              WHERE rt->>'type' != 'paragraph_break'),
              '[{"text":""}]'::jsonb
            )
          )
          WHEN 'quote' THEN jsonb_build_object(
            'type', 'blockquote',
            'children', jsonb_build_array(jsonb_build_object(
              'type', 'p',
              'children', COALESCE(
                (SELECT jsonb_agg(jsonb_build_object('text', COALESCE(rt->>'text', '')))
                 FROM jsonb_array_elements(child.properties->'rich_text') AS rt
                 WHERE rt->>'type' != 'paragraph_break'),
                '[{"text":""}]'::jsonb
              )
            ))
          )
          WHEN 'divider' THEN jsonb_build_object(
            'type', 'hr',
            'children', '[{"text":""}]'::jsonb
          )
          WHEN 'callout' THEN jsonb_build_object(
            'type', 'callout',
            'icon', COALESCE(child.properties->>'icon', '💡'),
            'children', COALESCE(
              (SELECT jsonb_agg(jsonb_build_object('text', COALESCE(rt->>'text', '')))
               FROM jsonb_array_elements(child.properties->'rich_text') AS rt
               WHERE rt->>'type' != 'paragraph_break'),
              '[{"text":""}]'::jsonb
            )
          )
          WHEN 'code' THEN jsonb_build_object(
            'type', 'code_block',
            'children', jsonb_build_array(jsonb_build_object(
              'type', 'code_line',
              'children', COALESCE(
                (SELECT jsonb_agg(jsonb_build_object('text', COALESCE(rt->>'text', '')))
                 FROM jsonb_array_elements(child.properties->'rich_text') AS rt
                 WHERE rt->>'type' != 'paragraph_break'),
                '[{"text":""}]'::jsonb
              )
            ))
          )
          WHEN 'toggle-list' THEN jsonb_build_object(
            'type', 'toggle',
            'children', COALESCE(
              (SELECT jsonb_agg(jsonb_build_object('text', COALESCE(rt->>'text', '')))
               FROM jsonb_array_elements(child.properties->'rich_text') AS rt
               WHERE rt->>'type' != 'paragraph_break'),
              '[{"text":""}]'::jsonb
            )
          )
          ELSE jsonb_build_object(
            'type', 'p',
            'children', COALESCE(
              (SELECT jsonb_agg(jsonb_build_object('text', COALESCE(rt->>'text', '')))
               FROM jsonb_array_elements(child.properties->'rich_text') AS rt
               WHERE rt->>'type' != 'paragraph_break'),
              '[{"text":""}]'::jsonb
            )
          )
        END
        ORDER BY child.sort_order
      )
      FROM blocks AS child
      WHERE child.parent_id = page.id
        AND child.alive = true
        AND child.type != 'page'
    ),
    '[{"type":"p","children":[{"text":""}]}]'::jsonb
  )
)
WHERE page.type = 'page'
  AND page.alive = true
  AND NOT (page.properties ? 'content');

-- Step 2: Soft-delete migrated child blocks (content now lives in page.properties.content).
UPDATE blocks
SET alive = false
WHERE parent_id IN (SELECT id FROM blocks WHERE type = 'page' AND alive = true)
  AND type != 'page'
  AND alive = true;
