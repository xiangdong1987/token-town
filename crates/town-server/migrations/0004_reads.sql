-- M3：每位玩家在每座岛上读到的岛史序号，用于离线摘要。只增不减。

CREATE TABLE island_reads (
    player_id BIGINT NOT NULL REFERENCES players(id),
    island_id BIGINT NOT NULL REFERENCES islands(id),
    last_seq BIGINT NOT NULL CHECK (last_seq >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (player_id, island_id)
);
