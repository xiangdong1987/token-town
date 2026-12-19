-- 岛上作品 P0：每岛一个展位（当前展品 + 展位版本），AI 以 artifact 提案提交，本人确认后发布。
-- 展位版本从 0 开始，发布、撤展、最后一栋工作室拆除清空作品时递增；空展位也保留版本，避免老提案覆盖新作。
-- 位置不存库：读取时取当前第一栋工作室（按 y、x 升序）。
-- 锁顺序：提案行 → 岛 → 展位行 → 成员。

ALTER TABLE proposals DROP CONSTRAINT proposals_kind_check;
ALTER TABLE proposals ADD CONSTRAINT proposals_kind_check
    CHECK (kind IN ('apply', 'buy', 'note', 'redesign', 'artifact'));

CREATE TABLE island_artifacts (
    island_id BIGINT PRIMARY KEY REFERENCES islands(id) ON DELETE CASCADE,
    revision BIGINT NOT NULL DEFAULT 0 CHECK (revision >= 0),
    title TEXT,
    description TEXT,
    format TEXT CHECK (format IN ('png', 'markdown', 'html')),
    -- png 为纯 base64，其余为 UTF-8 文本；上限由服务端校验（64 KiB）。
    content TEXT,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (title IS NULL AND description IS NULL AND format IS NULL AND content IS NULL)
        OR (title IS NOT NULL AND description IS NOT NULL AND format IS NOT NULL AND content IS NOT NULL)
    )
);

-- 已处理或已过期的作品提案要及时清掉正文；这个索引只覆盖仍带正文的作品提案。
CREATE INDEX proposals_artifact_content ON proposals (id)
    WHERE kind = 'artifact' AND payload ? 'content';
