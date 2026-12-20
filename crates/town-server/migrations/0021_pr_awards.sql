-- M5b 发奖：`town-server award` 给合并 PR 的作者发游戏币。
-- 只加表、放宽约束：滚动更新期间旧版本照常写 admin_adjust 账本行与原有处置类型。

ALTER TABLE admin_actions DROP CONSTRAINT admin_actions_action_check,
    ADD CONSTRAINT admin_actions_action_check
    CHECK (action IN ('freeze', 'unfreeze', 'adjust', 'takedown', 'set_param', 'award'));

-- 运营写的账本行（调整单、发奖）必须关联处置记录，玩家命令的账本行不能用这两个原因。
ALTER TABLE ledger DROP CONSTRAINT ledger_admin_adjust,
    ADD CONSTRAINT ledger_admin_adjust
    CHECK ((reason IN ('admin_adjust', 'pr_award')) = (admin_action_id IS NOT NULL));

-- 同一仓库同一 PR 只发一次；仓库名存小写。只追加。
CREATE TABLE pr_awards (
    repo TEXT NOT NULL,
    pr_number BIGINT NOT NULL,
    admin_action_id BIGINT NOT NULL REFERENCES admin_actions(id),
    player_id BIGINT NOT NULL REFERENCES players(id),
    amount INTEGER NOT NULL CHECK (amount BETWEEN 1 AND 100000),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (repo, pr_number)
);

CREATE TRIGGER pr_awards_append_only
    BEFORE UPDATE OR DELETE ON pr_awards
    FOR EACH ROW EXECUTE FUNCTION forbid_change();
