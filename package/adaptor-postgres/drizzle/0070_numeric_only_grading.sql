-- Numeric-only grading cutover: remove mention-based mark entry, assigned mention points,
-- mode/units/provenance metadata, and custom aggregate labels.
ALTER TABLE assessment_results DROP CONSTRAINT IF EXISTS assessment_results_designation_check;
--> statement-breakpoint
DELETE FROM assessment_results
WHERE (designation = 'scored' AND score IS NULL)
   OR (mention_id IS NOT NULL AND score IS NULL)
   OR (original_entry->>'kind' = 'mention');
--> statement-breakpoint
ALTER TABLE assessment_results DROP COLUMN IF EXISTS mention_id;
--> statement-breakpoint
ALTER TABLE assessment_results ADD CONSTRAINT assessment_results_designation_check CHECK (
  designation IS NULL OR
  (designation = 'scored' AND score IS NOT NULL) OR
  (designation IN ('absent', 'exempt') AND score IS NULL)
);
--> statement-breakpoint
UPDATE assessment_results
SET calculation = calculation - 'mode' - 'units' - 'provenance'
WHERE jsonb_typeof(calculation) = 'object'
  AND calculation ?| array['mode', 'units', 'provenance'];
--> statement-breakpoint
ALTER TABLE report_card_results DROP COLUMN IF EXISTS aggregate_label;
--> statement-breakpoint
UPDATE report_card_results
SET
  grading = CASE
    WHEN jsonb_typeof(grading) = 'object' THEN grading - 'mode' - 'units' - 'provenance'
    ELSE grading
  END,
  section_results = CASE
    WHEN jsonb_typeof(section_results) = 'array' THEN COALESCE((
      SELECT jsonb_agg(
        CASE
          WHEN jsonb_typeof(s) = 'object' THEN
            (
              CASE
                WHEN jsonb_typeof(s->'grading') = 'object'
                  THEN jsonb_set(s, '{grading}', (s->'grading') - 'mode' - 'units' - 'provenance')
                ELSE s
              END
            ) ||
            CASE
              WHEN jsonb_typeof(s->'subResults') = 'array' THEN jsonb_build_object(
                'subResults',
                COALESCE((
                  SELECT jsonb_agg(
                    CASE
                      WHEN jsonb_typeof(c) = 'object' AND jsonb_typeof(c->'grading') = 'object'
                        THEN jsonb_set(c, '{grading}', (c->'grading') - 'mode' - 'units' - 'provenance')
                      ELSE c
                    END
                  )
                  FROM jsonb_array_elements(s->'subResults') AS c
                ), '[]'::jsonb)
              )
              ELSE '{}'::jsonb
            END
          ELSE s
        END
      )
      FROM jsonb_array_elements(section_results) AS s
    ), '[]'::jsonb)
    ELSE section_results
  END
WHERE grading IS NOT NULL OR jsonb_typeof(section_results) = 'array';
--> statement-breakpoint
UPDATE report_card_results
SET revised_draft = (
  (revised_draft - 'aggregateLabel') ||
  CASE
    WHEN jsonb_typeof(revised_draft->'grading') = 'object'
      THEN jsonb_build_object('grading', (revised_draft->'grading') - 'mode' - 'units' - 'provenance')
    ELSE '{}'::jsonb
  END ||
  CASE
    WHEN jsonb_typeof(revised_draft->'sectionResults') = 'array' THEN jsonb_build_object(
      'sectionResults',
      COALESCE((
        SELECT jsonb_agg(
          CASE
            WHEN jsonb_typeof(s) = 'object' THEN
              (
                CASE
                  WHEN jsonb_typeof(s->'grading') = 'object'
                    THEN jsonb_set(s, '{grading}', (s->'grading') - 'mode' - 'units' - 'provenance')
                  ELSE s
                END
              ) ||
              CASE
                WHEN jsonb_typeof(s->'subResults') = 'array' THEN jsonb_build_object(
                  'subResults',
                  COALESCE((
                    SELECT jsonb_agg(
                      CASE
                        WHEN jsonb_typeof(c) = 'object' AND jsonb_typeof(c->'grading') = 'object'
                          THEN jsonb_set(c, '{grading}', (c->'grading') - 'mode' - 'units' - 'provenance')
                        ELSE c
                      END
                    )
                    FROM jsonb_array_elements(s->'subResults') AS c
                  ), '[]'::jsonb)
                )
                ELSE '{}'::jsonb
              END
            ELSE s
          END
        )
        FROM jsonb_array_elements(revised_draft->'sectionResults') AS s
      ), '[]'::jsonb)
    )
    ELSE '{}'::jsonb
  END
)
WHERE jsonb_typeof(revised_draft) = 'object';
--> statement-breakpoint
UPDATE report_card_results
SET publication_history = COALESCE((
  SELECT jsonb_agg(
    CASE
      WHEN jsonb_typeof(snap) = 'object' THEN
        (snap - 'aggregateLabel') ||
        CASE
          WHEN jsonb_typeof(snap->'grading') = 'object'
            THEN jsonb_build_object('grading', (snap->'grading') - 'mode' - 'units' - 'provenance')
          ELSE '{}'::jsonb
        END ||
        CASE
          WHEN jsonb_typeof(snap->'sectionResults') = 'array' THEN jsonb_build_object(
            'sectionResults',
            COALESCE((
              SELECT jsonb_agg(
                CASE
                  WHEN jsonb_typeof(s) = 'object' THEN
                    (
                      CASE
                        WHEN jsonb_typeof(s->'grading') = 'object'
                          THEN jsonb_set(s, '{grading}', (s->'grading') - 'mode' - 'units' - 'provenance')
                        ELSE s
                      END
                    ) ||
                    CASE
                      WHEN jsonb_typeof(s->'subResults') = 'array' THEN jsonb_build_object(
                        'subResults',
                        COALESCE((
                          SELECT jsonb_agg(
                            CASE
                              WHEN jsonb_typeof(c) = 'object' AND jsonb_typeof(c->'grading') = 'object'
                                THEN jsonb_set(c, '{grading}', (c->'grading') - 'mode' - 'units' - 'provenance')
                              ELSE c
                            END
                          )
                          FROM jsonb_array_elements(s->'subResults') AS c
                        ), '[]'::jsonb)
                      )
                      ELSE '{}'::jsonb
                    END
                  ELSE s
                END
              )
              FROM jsonb_array_elements(snap->'sectionResults') AS s
            ), '[]'::jsonb)
          )
          ELSE '{}'::jsonb
        END
      ELSE snap
    END
  )
  FROM jsonb_array_elements(publication_history) AS snap
), '[]'::jsonb)
WHERE jsonb_typeof(publication_history) = 'array'
  AND jsonb_array_length(publication_history) > 0;
--> statement-breakpoint
UPDATE grade_scales
SET ranges = COALESCE((
  SELECT jsonb_agg(
    CASE WHEN jsonb_typeof(r) = 'object' THEN r - 'gpaValue' ELSE r END
  )
  FROM jsonb_array_elements(ranges) AS r
), '[]'::jsonb)
WHERE jsonb_typeof(ranges) = 'array';
--> statement-breakpoint
UPDATE grade_levels
SET grading_policies = COALESCE((
  SELECT jsonb_agg(
    CASE
      WHEN jsonb_typeof(p) = 'object' THEN
        (p - 'mode' - 'aggregateLabel' - 'numericEquivalents') ||
        CASE
          WHEN jsonb_typeof(p->'scale') = 'object' AND jsonb_typeof(p->'scale'->'ranges') = 'array' THEN
            jsonb_build_object(
              'scale',
              jsonb_set(
                p->'scale',
                '{ranges}',
                COALESCE((
                  SELECT jsonb_agg(
                    CASE WHEN jsonb_typeof(r) = 'object' THEN r - 'gpaValue' ELSE r END
                  )
                  FROM jsonb_array_elements(p->'scale'->'ranges') AS r
                ), '[]'::jsonb)
              )
            )
          ELSE '{}'::jsonb
        END
      ELSE p
    END
  )
  FROM jsonb_array_elements(grading_policies) AS p
), '[]'::jsonb)
WHERE jsonb_typeof(grading_policies) = 'array'
  AND jsonb_array_length(grading_policies) > 0;
