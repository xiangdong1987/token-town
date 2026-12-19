-- M4：AI 提案。AI 只能提交，只有登录本人能在网页确认；确认时重验并走与 /commands 相同的执行路径。
-- digest 是所存 payload（JSONB 的规范文本）的 SHA-256，确认时重算比对，防止提交后被改。
-- 锁顺序：提案行在岛之前（提案 → 岛 → 成员 → 商品）；任何路径都不在持有岛锁之后再锁提案。

CREATE TABLE proposals (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    player_id BIGINT NOT NULL REFERENCES players(id),
    grant_id BIGINT NOT NULL REFERENCES agent_grants(id),
    kind TEXT NOT NULL CHECK (kind IN ('apply', 'buy')),
    island_id BIGINT NOT NULL REFERENCES islands(id),
    payload JSONB NOT NULL,
    digest BYTEA NOT NULL,
    preview JSONB NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending'
        CHECK (status IN ('pending', 'confirmed', 'rejected', 'expired', 'revoked', 'failed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL DEFAULT now() + interval '5 minutes',
    decided_at TIMESTAMPTZ,
    result JSONB
);

CREATE INDEX proposals_owner ON proposals (world_id, player_id, id);
CREATE INDEX proposals_pending_grant ON proposals (grant_id) WHERE status = 'pending';
