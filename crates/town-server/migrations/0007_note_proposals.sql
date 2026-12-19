-- M4：提案增加 note（岛主手记，例如 AI 写的开张故事；确认后以玩家本人名义写入）。
ALTER TABLE proposals DROP CONSTRAINT proposals_kind_check;
ALTER TABLE proposals ADD CONSTRAINT proposals_kind_check CHECK (kind IN ('apply', 'buy', 'note'));
