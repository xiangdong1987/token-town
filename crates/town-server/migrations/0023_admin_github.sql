-- 运营后台用 GitHub 登录：运营账号可以绑一个 GitHub 数字 ID（命令行 admin link-github），
-- GitHub 回调后先签发一张 5 分钟、只能用一次的登录票，再凭票加验证码换成正式会话。
-- 只加可空列和新表，start-first 滚动更新期间旧版本不受影响。

ALTER TABLE admin_users ADD COLUMN github_id BIGINT UNIQUE;
-- 只用于展示，每次 GitHub 登录时刷新。
ALTER TABLE admin_users ADD COLUMN github_login TEXT;

CREATE TABLE admin_login_tickets (
    id BIGSERIAL PRIMARY KEY,
    admin_id BIGINT NOT NULL REFERENCES admin_users(id),
    -- 签发时绑定的 GitHub；兑换时账号必须仍绑着它（解绑、改绑后旧票据作废）。
    github_id BIGINT NOT NULL,
    token_hash BYTEA NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
