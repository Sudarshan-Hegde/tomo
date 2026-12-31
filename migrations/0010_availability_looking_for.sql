-- "Looking for" tags, usual play times, and a timezone for matching people who are online together.
ALTER TABLE profiles ADD COLUMN looking_for TEXT[] NOT NULL DEFAULT '{}'
    CHECK (cardinality(looking_for) <= 4);
ALTER TABLE profiles ADD COLUMN play_times TEXT[] NOT NULL DEFAULT '{}'
    CHECK (cardinality(play_times) <= 8);
-- Minutes ahead of UTC. The browser fills this in from now on.
ALTER TABLE profiles ADD COLUMN utc_offset_minutes SMALLINT NOT NULL DEFAULT 0
    CHECK (utc_offset_minutes BETWEEN -720 AND 840);

-- Give existing profiles a sensible timezone from the region they picked (standard time).
UPDATE profiles SET utc_offset_minutes = CASE region
    WHEN 'India (IST)'  THEN 330
    WHEN 'Europe (CET)' THEN 60
    WHEN 'NA East'      THEN -300
    WHEN 'NA West'      THEN -480
    WHEN 'SEA'          THEN 480
    ELSE 0
END;
