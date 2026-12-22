-- 用 GitHub 开放注册（TOWN_OPEN_SIGNUP=1）：不要邀请码入驻的玩家各记一行，
-- 用来数每日名额，也方便日后排查小号。只加新表，滚动更新期间旧版本不受影响。

CREATE TABLE open_signups (
    player_id BIGINT PRIMARY KEY REFERENCES players(id),
    github_id BIGINT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX open_signups_created ON open_signups (created_at);
