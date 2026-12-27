-- An idea has no day yet, and SQLite can't drop NOT NULL: a new table.
CREATE TABLE new_activities (
    id             TEXT PRIMARY KEY NOT NULL,
    trip_id        TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    day            TEXT,
    position       INTEGER NOT NULL,
    title          TEXT NOT NULL CHECK (length(title) > 0),
    notes          TEXT NOT NULL,
    start_time     TEXT,
    end_time       TEXT,
    travel_minutes INTEGER CHECK (travel_minutes >= 0),
    latitude       REAL CHECK (latitude BETWEEN -90 AND 90),
    longitude      REAL CHECK (longitude >= -180 AND longitude < 180),
    estimated_cost INTEGER CHECK (estimated_cost >= 0),
    kind           TEXT NOT NULL DEFAULT 'other',
    place_name     TEXT NOT NULL DEFAULT '',
    address        TEXT NOT NULL DEFAULT '',
    done           INTEGER NOT NULL DEFAULT 0 CHECK (done IN (0, 1)),
    CHECK ((latitude IS NULL) = (longitude IS NULL))
) STRICT;
INSERT INTO new_activities (id, trip_id, day, position, title, notes, start_time, end_time, travel_minutes, latitude,
    longitude, estimated_cost)
SELECT id, trip_id, day, position, title, notes, start_time, end_time, travel_minutes, latitude, longitude,
    estimated_cost
FROM activities;
DROP TABLE activities;
ALTER TABLE new_activities RENAME TO activities;
CREATE INDEX activities_by_day ON activities (trip_id, day, position, id);

-- Ways between two stops that the route service found, so that a plan has them
-- without a network. They can be asked for again, so no backup takes them.
CREATE TABLE routes (
    mode           TEXT NOT NULL,
    from_latitude  REAL NOT NULL,
    from_longitude REAL NOT NULL,
    to_latitude    REAL NOT NULL,
    to_longitude   REAL NOT NULL,
    metres         REAL NOT NULL,
    seconds        REAL NOT NULL,
    -- Pairs of latitude and longitude in millionths of a degree, four bytes each.
    line           BLOB NOT NULL,
    found_at_ms    INTEGER NOT NULL,
    PRIMARY KEY (mode, from_latitude, from_longitude, to_latitude, to_longitude)
) STRICT;
CREATE INDEX routes_by_age ON routes (found_at_ms);
