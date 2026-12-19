-- M5a：外部身份绑定（本期只有 GitHub，以后 Steam 复用）与运营一次性登录链接。

CREATE TABLE external_identities (
    id BIGSERIAL PRIMARY KEY,
    player_id BIGINT NOT NULL REFERENCES players(id),
    provider TEXT NOT NULL CHECK (provider IN ('github')),
    -- 提供方的不可变用户编号（GitHub 的数字 id）。
    subject TEXT NOT NULL,
    -- 提供方用户名，仅用于展示，每次登录刷新。
    login TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (provider, subject),
    UNIQUE (player_id, provider)
);

-- 只存令牌摘要；15 分钟过期，用一次作废。
CREATE TABLE login_links (
    id BIGSERIAL PRIMARY KEY,
    player_id BIGINT NOT NULL REFERENCES players(id),
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ
);
