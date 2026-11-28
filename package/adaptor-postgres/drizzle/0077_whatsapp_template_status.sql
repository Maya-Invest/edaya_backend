-- Latest Meta review status for each WhatsApp template variant, from the status webhook and the hourly catalog refresh.
CREATE TABLE notify.whatsapp_template_status (
  name text NOT NULL,
  language text NOT NULL,
  status text NOT NULL CHECK (status IN ('approved', 'pending', 'paused', 'rejected', 'disabled', 'unknown')),
  body_text text,
  button_text text,
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  PRIMARY KEY (name, language)
);
