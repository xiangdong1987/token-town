-- M5b 发奖提示：每位成员在每个世界里看过的发奖账本行，用于离线摘要「你的贡献 PR #n 获得奖励」。
-- 只加表与索引：滚动更新期间旧版本不读不写它，照常运行。

-- 看过的最后一笔 pr_award 账本行编号，只增不减；没有行等同于 0（从没看过）。
CREATE TABLE award_reads (
    world_id BIGINT NOT NULL,
    player_id BIGINT NOT NULL,
    last_ledger_id BIGINT NOT NULL CHECK (last_ledger_id >= 0),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (world_id, player_id),
    FOREIGN KEY (world_id, player_id) REFERENCES memberships(world_id, player_id)
);

-- 摘要按账本行的处置记录找 PR 编号；一条处置记录只对应一笔发奖（award 每次都新写处置记录），重复会让摘要多出一行。
CREATE UNIQUE INDEX pr_awards_admin_action ON pr_awards (admin_action_id);
