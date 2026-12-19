-- v0.3 经济管理后台第一期：运营账号与会话、只追加的处置记录、成员冻结、账本调整单。
-- 线上是 start-first 滚动更新，本迁移执行后旧版本仍在服务：只加表、加可空列、放宽约束，
-- 旧代码写账本时总是带 command_id，读写都不受影响。

CREATE TABLE admin_users (
    id BIGSERIAL PRIMARY KEY,
    username TEXT NOT NULL UNIQUE CHECK (username ~ '^[a-z0-9_.-]{2,32}$'),
    role TEXT NOT NULL CHECK (role IN ('viewer', 'operator')),
    -- 密码由服务器随机生成，只存 SHA-256 摘要。
    password_hash BYTEA NOT NULL,
    -- TOTP 密钥只能明文保存（验证时要用原值计算）。
    totp_secret BYTEA NOT NULL,
    -- 最近一次验证通过的 TOTP 时间步；同一步的码不能再用。
    totp_last_step BIGINT,
    failed_logins INTEGER NOT NULL DEFAULT 0,
    locked_until TIMESTAMPTZ,
    disabled_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE admin_sessions (
    id BIGSERIAL PRIMARY KEY,
    admin_id BIGINT NOT NULL REFERENCES admin_users(id),
    token_hash BYTEA NOT NULL UNIQUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ
);

-- 每次处置一行，只追加。
CREATE TABLE admin_actions (
    id BIGSERIAL PRIMARY KEY,
    admin_id BIGINT NOT NULL REFERENCES admin_users(id),
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    action TEXT NOT NULL CHECK (action IN ('freeze', 'unfreeze', 'adjust', 'takedown', 'set_param')),
    target_player_id BIGINT REFERENCES players(id),
    reason TEXT NOT NULL CHECK (length(btrim(reason)) BETWEEN 1 AND 500),
    payload JSONB NOT NULL,
    idempotency_key TEXT NOT NULL,
    payload_hash BYTEA NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (admin_id, idempotency_key)
);
CREATE INDEX admin_actions_target ON admin_actions (target_player_id, id);

CREATE FUNCTION forbid_change() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION '% 只能追加，不能 %', TG_TABLE_NAME, TG_OP;
END;
$$;

CREATE TRIGGER admin_actions_append_only
    BEFORE UPDATE OR DELETE ON admin_actions
    FOR EACH ROW EXECUTE FUNCTION forbid_change();

-- 成员当前的冻结状态；历史在 admin_actions。冻结只禁止经济写入。
CREATE TABLE member_flags (
    world_id BIGINT NOT NULL,
    player_id BIGINT NOT NULL,
    frozen BOOLEAN NOT NULL,
    reason TEXT NOT NULL,
    admin_action_id BIGINT NOT NULL REFERENCES admin_actions(id),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (world_id, player_id),
    FOREIGN KEY (world_id, player_id) REFERENCES memberships(world_id, player_id)
);

-- 调整单写新账本行：不属于任何玩家命令，改由处置记录关联。
ALTER TABLE ledger ALTER COLUMN command_id DROP NOT NULL;
ALTER TABLE ledger ADD COLUMN admin_action_id BIGINT REFERENCES admin_actions(id);
ALTER TABLE ledger ADD CONSTRAINT ledger_one_source
    CHECK ((command_id IS NULL) <> (admin_action_id IS NULL));
ALTER TABLE ledger ADD CONSTRAINT ledger_admin_adjust
    CHECK ((reason = 'admin_adjust') = (admin_action_id IS NOT NULL));
CREATE INDEX ledger_player ON ledger (world_id, player_id, id);
CREATE INDEX ledger_created ON ledger (world_id, created_at);

-- 账本只追加：补发、扣回都写新行，旧行不改不删。
CREATE TRIGGER ledger_append_only
    BEFORE UPDATE OR DELETE ON ledger
    FOR EACH ROW EXECUTE FUNCTION forbid_change();
