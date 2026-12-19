ALTER TABLE islands ADD COLUMN design JSONB NOT NULL DEFAULT '{}';
-- 旧报价可以跨补货版本成交，但名称变更后必须重新确认。
ALTER TABLE listings ADD COLUMN name_version BIGINT NOT NULL DEFAULT 0;
