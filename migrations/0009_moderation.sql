-- Moderation: who may review reports, banned accounts, and how each report was closed.

-- Granted by hand, never through the API:
--   UPDATE users SET is_moderator = true WHERE discord_id = '<your Discord user id>';
ALTER TABLE users ADD COLUMN is_moderator BOOLEAN NOT NULL DEFAULT false;

-- A banned account cannot sign in, its sessions stop working, and nobody else can see it.
ALTER TABLE users ADD COLUMN banned_at TIMESTAMPTZ;
ALTER TABLE users ADD COLUMN banned_by UUID REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE users ADD COLUMN ban_reason TEXT NOT NULL DEFAULT ''
    CHECK (char_length(ban_reason) <= 500);

-- Until now every report was 'open', so this constraint holds for existing rows.
ALTER TABLE reports ADD CONSTRAINT reports_status_valid
    CHECK (status IN ('open', 'dismissed', 'actioned'));
ALTER TABLE reports ADD COLUMN resolved_at TIMESTAMPTZ;
ALTER TABLE reports ADD COLUMN resolved_by UUID REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE reports ADD COLUMN resolution_note TEXT NOT NULL DEFAULT ''
    CHECK (char_length(resolution_note) <= 500);

CREATE INDEX reports_status_created_idx ON reports (status, created_at);
CREATE INDEX reports_reported_idx ON reports (reported_id);
