-- 既有岛从功能上线起计时，不追溯上线前的时长。
ALTER TABLE islands
    ADD COLUMN economy_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    ADD COLUMN warehouse JSONB NOT NULL DEFAULT '{}';
