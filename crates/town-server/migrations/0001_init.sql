-- M1：一个世界、玩家、邀请、会话、成员余额、岛屿、建筑、商品、账本、命令幂等与岛史事件。

CREATE TABLE worlds (
    id BIGSERIAL PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    epoch TIMESTAMPTZ NOT NULL DEFAULT now(),
    map_seed BIGINT NOT NULL
);

CREATE TABLE players (
    id BIGSERIAL PRIMARY KEY,
    nickname TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE invites (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    code_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    redeemed_by BIGINT REFERENCES players(id),
    redeemed_at TIMESTAMPTZ
);

CREATE TABLE sessions (
    id BIGSERIAL PRIMARY KEY,
    player_id BIGINT NOT NULL REFERENCES players(id),
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

CREATE TABLE memberships (
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    player_id BIGINT NOT NULL REFERENCES players(id),
    balance INTEGER NOT NULL CHECK (balance >= 0),
    last_claim_day INTEGER,
    joined_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (world_id, player_id)
);

CREATE TABLE islands (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL,
    owner_id BIGINT NOT NULL,
    seed BIGINT NOT NULL,
    terrain_v1 TEXT NOT NULL,
    version BIGINT NOT NULL DEFAULT 0,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (world_id, owner_id),
    FOREIGN KEY (world_id, owner_id) REFERENCES memberships(world_id, player_id)
);

CREATE TABLE buildings (
    id BIGSERIAL PRIMARY KEY,
    island_id BIGINT NOT NULL REFERENCES islands(id),
    x SMALLINT NOT NULL CHECK (x BETWEEN 0 AND 31),
    y SMALLINT NOT NULL CHECK (y BETWEEN 0 AND 31),
    kind TEXT NOT NULL CHECK (kind IN ('home', 'tree', 'shop')),
    name TEXT,
    creator_id BIGINT NOT NULL REFERENCES players(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (island_id, x, y)
);
CREATE UNIQUE INDEX buildings_one_home_one_shop ON buildings (island_id, kind) WHERE kind IN ('home', 'shop');

CREATE TABLE listings (
    id BIGSERIAL PRIMARY KEY,
    shop_id BIGINT NOT NULL UNIQUE REFERENCES buildings(id),
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    icon TEXT NOT NULL,
    price INTEGER NOT NULL CHECK (price BETWEEN 1 AND 20),
    stock INTEGER NOT NULL CHECK (stock BETWEEN 0 AND 20),
    version BIGINT NOT NULL DEFAULT 0
);

CREATE TABLE commands (
    id BIGSERIAL PRIMARY KEY,
    player_id BIGINT NOT NULL REFERENCES players(id),
    idempotency_key TEXT NOT NULL,
    payload_hash BYTEA NOT NULL,
    result JSONB,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (player_id, idempotency_key)
);

CREATE TABLE ledger (
    id BIGSERIAL PRIMARY KEY,
    command_id BIGINT NOT NULL REFERENCES commands(id),
    world_id BIGINT NOT NULL,
    player_id BIGINT NOT NULL,
    delta INTEGER NOT NULL,
    reason TEXT NOT NULL,
    balance_after INTEGER NOT NULL CHECK (balance_after >= 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    FOREIGN KEY (world_id, player_id) REFERENCES memberships(world_id, player_id)
);
-- 每个成员只能领一次启动金
CREATE UNIQUE INDEX ledger_one_settle_grant ON ledger (world_id, player_id) WHERE reason = 'settle';

CREATE TABLE events (
    id BIGSERIAL PRIMARY KEY,
    island_id BIGINT NOT NULL REFERENCES islands(id),
    seq BIGINT NOT NULL,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    command_id BIGINT NOT NULL REFERENCES commands(id),
    type TEXT NOT NULL,
    actor_id BIGINT NOT NULL REFERENCES players(id),
    occurred_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    schema_version INTEGER NOT NULL,
    payload JSONB NOT NULL,
    UNIQUE (island_id, seq)
);
