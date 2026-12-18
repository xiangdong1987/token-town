-- M4：AI 凭据。只保存令牌的 SHA-256 摘要，明文只在创建时返回一次。
-- 凭据属于（世界，玩家）；read 只能读，propose 还能提交提案（提案仍须本人在网页确认）。

CREATE TABLE agent_grants (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    player_id BIGINT NOT NULL REFERENCES players(id),
    scope TEXT NOT NULL CHECK (scope IN ('read', 'propose')),
    label TEXT NOT NULL,
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    last_used_at TIMESTAMPTZ,
    CHECK (expires_at <= created_at + interval '7 days')
);

CREATE INDEX agent_grants_owner ON agent_grants (world_id, player_id, id);
