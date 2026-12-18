-- M2：跨岛购买。每笔成交一行，保存成交当时的店名、商品名、图标与单价快照。

CREATE TABLE purchases (
    id BIGSERIAL PRIMARY KEY,
    world_id BIGINT NOT NULL REFERENCES worlds(id),
    -- 一条命令至多一笔成交：重试不会产生第二笔
    command_id BIGINT NOT NULL UNIQUE REFERENCES commands(id),
    buyer_id BIGINT NOT NULL,
    seller_id BIGINT NOT NULL,
    listing_id BIGINT NOT NULL REFERENCES listings(id),
    seller_island_id BIGINT NOT NULL REFERENCES islands(id),
    unit_price INTEGER NOT NULL CHECK (unit_price BETWEEN 1 AND 20),
    shop_name TEXT NOT NULL,
    product_name TEXT NOT NULL,
    icon TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (buyer_id <> seller_id),
    FOREIGN KEY (world_id, buyer_id) REFERENCES memberships(world_id, player_id),
    FOREIGN KEY (world_id, seller_id) REFERENCES memberships(world_id, player_id)
);
-- 背包：按买家取最新的若干条
CREATE INDEX purchases_by_buyer ON purchases (world_id, buyer_id, id DESC);
