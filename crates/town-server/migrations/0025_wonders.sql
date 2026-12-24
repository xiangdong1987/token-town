-- 岛上奇观：占多格的作品。规则只认编号和格子（见 town-core），标题、简介与图集存在这里。
-- AI 以 wonder 提案提交，本人确认后建成；拆除只记时间，图集按规则清除。
-- 只加表、放宽约束：滚动更新期间旧版本照常工作（开关默认关闭，见 docs/deploy.md）。

CREATE TABLE wonders (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    island_id BIGINT NOT NULL REFERENCES islands(id) ON DELETE CASCADE,
    author_id BIGINT NOT NULL REFERENCES players(id),
    title TEXT NOT NULL,
    description TEXT NOT NULL,
    model TEXT NOT NULL,
    pieces SMALLINT NOT NULL,
    piece_height SMALLINT NOT NULL,
    cells JSONB NOT NULL,              -- [[列,行,块号],…]
    atlas BYTEA,                       -- NULL：图片已删除
    removed_at TIMESTAMPTZ,            -- NULL：还在岛上
    purge_after TIMESTAMPTZ,           -- 拆除后图片保留到何时
    hidden_at TIMESTAMPTZ,
    hidden_reason TEXT,
    reviewed_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX wonders_on_island ON wonders (island_id) WHERE removed_at IS NULL;

-- 同一人对同一件只记一次。
CREATE TABLE wonder_reports (
    wonder_id BIGINT NOT NULL REFERENCES wonders(id) ON DELETE CASCADE,
    reporter_id BIGINT NOT NULL REFERENCES players(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (wonder_id, reporter_id)
);

ALTER TABLE proposals DROP CONSTRAINT proposals_kind_check;
ALTER TABLE proposals ADD CONSTRAINT proposals_kind_check
    CHECK (kind IN ('apply', 'buy', 'note', 'redesign', 'artifact', 'wonder'));

-- 同 proposals_artifact_content：只覆盖仍带正文的奇观提案。
CREATE INDEX proposals_wonder_content ON proposals (id)
    WHERE kind = 'wonder' AND payload ? 'content';

-- 运营恢复被下架的奇观。
ALTER TABLE admin_actions DROP CONSTRAINT admin_actions_action_check,
    ADD CONSTRAINT admin_actions_action_check
    CHECK (action IN ('freeze', 'unfreeze', 'adjust', 'takedown', 'set_param', 'award', 'restore'));
