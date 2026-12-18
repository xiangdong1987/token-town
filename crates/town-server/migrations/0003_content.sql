-- M3：玩家写下的文字（签名簿留言与岛主手记）、举报。
-- 正文只存这里；岛史事件只记 content_id，读取时按当前状态填正文或占位符。

CREATE TABLE content (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    -- 被写的那座岛（签名簿所在岛 / 手记所在岛）
    island_id BIGINT NOT NULL REFERENCES islands(id),
    author_id BIGINT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('note', 'message')),
    body TEXT NOT NULL,
    -- 手记挂的事件序号；留言为空
    about_seq BIGINT,
    status TEXT NOT NULL DEFAULT 'visible' CHECK (status IN ('visible', 'hidden_by_owner', 'removed')),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((kind = 'note') = (about_seq IS NOT NULL)),
    FOREIGN KEY (world_id, author_id) REFERENCES memberships(world_id, player_id),
    -- 手记只能挂在本岛已有的事件上
    FOREIGN KEY (island_id, about_seq) REFERENCES events(island_id, seq)
);
-- 签名簿：按岛取最新的若干条留言
CREATE INDEX content_guestbook ON content (island_id, id DESC) WHERE kind = 'message';

CREATE TABLE reports (
    id BIGSERIAL PRIMARY KEY,
    content_id BIGINT NOT NULL REFERENCES content(id),
    reporter_id BIGINT NOT NULL REFERENCES players(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- 每人每条只记一次
    UNIQUE (content_id, reporter_id)
);
