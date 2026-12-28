-- Documents and memories outlive their trip: deleting a trip only takes the
-- link away. The files themselves are next to the database, named by their ID.
CREATE TABLE documents (
    id            TEXT PRIMARY KEY NOT NULL,
    trip_id       TEXT REFERENCES trips (id) ON DELETE SET NULL,
    kind          TEXT NOT NULL,
    title         TEXT NOT NULL CHECK (length(title) > 0),
    reference     TEXT NOT NULL,
    notes         TEXT NOT NULL,
    expires       TEXT,
    created_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX documents_by_trip ON documents (trip_id);

CREATE TABLE document_files (
    id          TEXT PRIMARY KEY NOT NULL,
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    position    INTEGER NOT NULL,
    name        TEXT NOT NULL,
    kind        TEXT NOT NULL,
    bytes       INTEGER NOT NULL CHECK (bytes >= 0)
) STRICT;
CREATE INDEX document_files_in_order ON document_files (document_id, position);

CREATE TABLE memories (
    id            TEXT PRIMARY KEY NOT NULL,
    trip_id       TEXT REFERENCES trips (id) ON DELETE SET NULL,
    day           TEXT NOT NULL,
    title         TEXT NOT NULL,
    body          TEXT NOT NULL,
    place_name    TEXT NOT NULL,
    latitude      REAL CHECK (latitude BETWEEN -90 AND 90),
    longitude     REAL CHECK (longitude >= -180 AND longitude < 180),
    highlight     INTEGER NOT NULL CHECK (highlight IN (0, 1)),
    album         TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    CHECK ((latitude IS NULL) = (longitude IS NULL))
) STRICT;
CREATE INDEX memories_by_trip ON memories (trip_id);

CREATE TABLE memory_photos (
    id        TEXT PRIMARY KEY NOT NULL,
    memory_id TEXT NOT NULL REFERENCES memories (id) ON DELETE CASCADE,
    position  INTEGER NOT NULL
) STRICT;
CREATE INDEX memory_photos_in_order ON memory_photos (memory_id, position);
