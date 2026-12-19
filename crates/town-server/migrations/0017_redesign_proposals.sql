-- 提案增加 redesign（一次布局改造；确认后走与网页改造相同的路径）。
ALTER TABLE proposals DROP CONSTRAINT proposals_kind_check;
ALTER TABLE proposals ADD CONSTRAINT proposals_kind_check CHECK (kind IN ('apply', 'buy', 'note', 'redesign'));
