CREATE TABLE IF NOT EXISTS staff_roles (
  id text PRIMARY KEY,
  school_id text NOT NULL,
  name text NOT NULL,
  is_active boolean NOT NULL DEFAULT true,
  created_at timestamp NOT NULL,
  updated_at timestamp NOT NULL,
  short_name text NOT NULL
);
--> statement-breakpoint
CREATE INDEX IF NOT EXISTS staff_roles_school_id_idx ON staff_roles (school_id);
--> statement-breakpoint
INSERT INTO staff_roles (id, school_id, short_name, name, is_active, created_at, updated_at)
SELECT 'sr-' || s.id || '-' || r.code, s.id, r.code, r.name, true, now(), now()
FROM schools s
CROSS JOIN (
  VALUES
    ('directeur', 'Directeur'),
    ('deputy_director', 'Directeur adjoint'),
    ('studies_director', 'Directeur des études'),
    ('educateur', 'Éducateur'),
    ('cpe', 'CPE'),
    ('secretary', 'Secrétaire'),
    ('accountant', 'Comptable'),
    ('it_admin', 'Administrateur informatique')
) AS r(code, name)
ON CONFLICT (id) DO NOTHING;
--> statement-breakpoint
ALTER TABLE calendar_events
  ADD COLUMN IF NOT EXISTS start_time text,
  ADD COLUMN IF NOT EXISTS end_time text,
  ADD COLUMN IF NOT EXISTS location text;
