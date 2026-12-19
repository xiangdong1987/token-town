-- M5a：已用过的 GitHub OAuth state（只存摘要），保证同一个 state 只能回调一次，
-- 即使浏览器重放了已被删除的 state cookie。过期后可清理。

CREATE TABLE oauth_states_used (
    state_hash BYTEA PRIMARY KEY,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX oauth_states_used_expires_at ON oauth_states_used (expires_at);
