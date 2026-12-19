-- 远程 MCP：OAuth 动态注册的客户端、授权码，以及「连接」（agent_grants 的 oauth 类型）。
-- 只加表、加可空列、放宽并拆分约束：旧版本代码读写 agent_grants 不受影响。

CREATE TABLE oauth_clients (
    id BIGSERIAL PRIMARY KEY,
    client_id TEXT NOT NULL UNIQUE,
    client_name TEXT NOT NULL,
    redirect_uris TEXT[] NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_authorized_at TIMESTAMPTZ
);

CREATE TABLE oauth_codes (
    code_hash BYTEA PRIMARY KEY,
    client_id BIGINT NOT NULL REFERENCES oauth_clients(id),
    player_id BIGINT NOT NULL REFERENCES players(id),
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    scope TEXT NOT NULL CHECK (scope IN ('read', 'propose')),
    redirect_uri TEXT NOT NULL,
    code_challenge TEXT NOT NULL,
    resource TEXT,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ
);

ALTER TABLE agent_grants
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'manual' CHECK (kind IN ('manual', 'oauth')),
    ADD COLUMN oauth_client_id BIGINT REFERENCES oauth_clients(id),
    ADD COLUMN refresh_token_hash BYTEA UNIQUE,
    ADD COLUMN prev_refresh_token_hash BYTEA UNIQUE,
    ADD COLUMN connection_expires_at TIMESTAMPTZ,
    ADD COLUMN refresh_rotated_at TIMESTAMPTZ,
    -- 发出这条连接的授权码摘要；授权码被重复使用时据此撤销连接。
    ADD COLUMN oauth_code_hash BYTEA;

-- 去掉 0005 里没起名字的 7 天 CHECK（按定义查找，不依赖自动生成的名字）。
DO $$
DECLARE
    c TEXT;
BEGIN
    FOR c IN
        SELECT conname FROM pg_constraint
        WHERE conrelid = 'agent_grants'::regclass
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%expires_at <= (created_at + ''7 days''%'
    LOOP
        EXECUTE format('ALTER TABLE agent_grants DROP CONSTRAINT %I', c);
    END LOOP;
END $$;

ALTER TABLE agent_grants ADD CONSTRAINT agent_grants_kind_rules CHECK (
    (kind = 'manual'
        AND expires_at <= created_at + interval '7 days'
        AND oauth_client_id IS NULL
        AND refresh_token_hash IS NULL
        AND prev_refresh_token_hash IS NULL
        AND connection_expires_at IS NULL
        AND refresh_rotated_at IS NULL
        AND oauth_code_hash IS NULL)
    OR
    (kind = 'oauth'
        AND oauth_client_id IS NOT NULL
        AND refresh_token_hash IS NOT NULL
        AND connection_expires_at IS NOT NULL
        AND connection_expires_at <= created_at + interval '30 days'
        AND expires_at <= connection_expires_at)
);

-- 连接轮换掉的刷新令牌摘要：再次出示（且已不是 prev）即视为重放，撤销整条连接。
-- 例外：by_grace 表示它是被宽限内的再轮换作废的（并发刷新的另一方），60 秒内出示只拒绝、不撤销。
-- 随连接最多存在 30 天，不单独清理。
CREATE TABLE oauth_retired_refresh (
    token_hash BYTEA PRIMARY KEY,
    grant_id BIGINT NOT NULL REFERENCES agent_grants(id),
    retired_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    by_grace BOOLEAN NOT NULL DEFAULT false
);
