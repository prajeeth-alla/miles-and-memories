-- Days are ISO dates and times are ISO times, both in the trip's local time.
-- Amounts are minor units of the currency beside them.
CREATE TABLE trips (
    id            TEXT PRIMARY KEY NOT NULL,
    name          TEXT NOT NULL CHECK (length(name) > 0),
    description   TEXT NOT NULL,
    start_day     TEXT NOT NULL,
    end_day       TEXT NOT NULL CHECK (end_day >= start_day),
    currency      TEXT NOT NULL CHECK (length(currency) = 3),
    budget        INTEGER CHECK (budget >= 0),
    archived      INTEGER NOT NULL CHECK (archived IN (0, 1)),
    created_at_ms INTEGER NOT NULL
) STRICT;
CREATE INDEX trips_by_start ON trips (start_day, id);

CREATE TABLE members (
    id        TEXT PRIMARY KEY NOT NULL,
    trip_id   TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    name      TEXT NOT NULL CHECK (length(name) > 0),
    role      TEXT NOT NULL,
    has_left  INTEGER NOT NULL CHECK (has_left IN (0, 1)),
    UNIQUE (trip_id, id)
) STRICT;

CREATE TABLE activities (
    id             TEXT PRIMARY KEY NOT NULL,
    trip_id        TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    day            TEXT NOT NULL,
    position       INTEGER NOT NULL,
    title          TEXT NOT NULL CHECK (length(title) > 0),
    notes          TEXT NOT NULL,
    start_time     TEXT,
    end_time       TEXT,
    travel_minutes INTEGER CHECK (travel_minutes >= 0),
    latitude       REAL CHECK (latitude BETWEEN -90 AND 90),
    longitude      REAL CHECK (longitude >= -180 AND longitude < 180),
    estimated_cost INTEGER CHECK (estimated_cost >= 0),
    CHECK ((latitude IS NULL) = (longitude IS NULL))
) STRICT;
CREATE INDEX activities_by_day ON activities (trip_id, day, position, id);

CREATE TABLE expenses (
    id            TEXT PRIMARY KEY NOT NULL,
    trip_id       TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    title         TEXT NOT NULL CHECK (length(title) > 0),
    category      TEXT NOT NULL,
    day           TEXT NOT NULL,
    currency      TEXT NOT NULL CHECK (length(currency) = 3),
    price         INTEGER NOT NULL CHECK (price > 0),
    tax           INTEGER NOT NULL CHECK (tax >= 0),
    tip           INTEGER NOT NULL CHECK (tip >= 0),
    -- How the person divided it, as JSON, to edit it again. Nothing reads
    -- amounts from it: they are in expense_shares.
    split         TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL,
    UNIQUE (trip_id, id)
) STRICT;
CREATE INDEX expenses_by_day ON expenses (trip_id, day DESC, id DESC);

-- A payer or a sharer is a member of the expense's own trip, and can't be
-- deleted while an expense names them.
CREATE TABLE expense_payers (
    trip_id    TEXT NOT NULL,
    expense_id TEXT NOT NULL,
    member_id  TEXT NOT NULL,
    amount     INTEGER NOT NULL CHECK (amount >= 0),
    PRIMARY KEY (expense_id, member_id),
    FOREIGN KEY (trip_id, expense_id) REFERENCES expenses (trip_id, id) ON DELETE CASCADE,
    FOREIGN KEY (trip_id, member_id) REFERENCES members (trip_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

CREATE TABLE expense_shares (
    trip_id    TEXT NOT NULL,
    expense_id TEXT NOT NULL,
    member_id  TEXT NOT NULL,
    amount     INTEGER NOT NULL CHECK (amount >= 0),
    PRIMARY KEY (expense_id, member_id),
    FOREIGN KEY (trip_id, expense_id) REFERENCES expenses (trip_id, id) ON DELETE CASCADE,
    FOREIGN KEY (trip_id, member_id) REFERENCES members (trip_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT, WITHOUT ROWID;

CREATE TABLE payments (
    id             TEXT PRIMARY KEY NOT NULL,
    trip_id        TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    from_member_id TEXT NOT NULL,
    to_member_id   TEXT NOT NULL CHECK (to_member_id <> from_member_id),
    currency       TEXT NOT NULL CHECK (length(currency) = 3),
    amount         INTEGER NOT NULL CHECK (amount > 0),
    day            TEXT NOT NULL,
    created_at_ms  INTEGER NOT NULL,
    FOREIGN KEY (trip_id, from_member_id) REFERENCES members (trip_id, id) DEFERRABLE INITIALLY DEFERRED,
    FOREIGN KEY (trip_id, to_member_id) REFERENCES members (trip_id, id) DEFERRABLE INITIALLY DEFERRED
) STRICT;
CREATE INDEX payments_by_trip ON payments (trip_id, day DESC, id DESC);

-- Each version of an expense, also of one that was deleted.
CREATE TABLE expense_history (
    id         INTEGER PRIMARY KEY,
    trip_id    TEXT NOT NULL REFERENCES trips (id) ON DELETE CASCADE,
    expense_id TEXT NOT NULL,
    change     TEXT NOT NULL CHECK (change IN ('created', 'edited', 'deleted')),
    at_ms      INTEGER NOT NULL,
    expense    TEXT NOT NULL
) STRICT;
CREATE INDEX expense_history_by_trip ON expense_history (trip_id, id DESC);

-- What this phone remembers for its owner, such as the last currency.
CREATE TABLE settings (
    name  TEXT PRIMARY KEY NOT NULL,
    value TEXT NOT NULL
) STRICT, WITHOUT ROWID;
