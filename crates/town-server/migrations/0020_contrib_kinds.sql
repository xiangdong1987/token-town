-- 玩家贡献的装饰以 `c-<id>` 存进建筑种类；只放宽约束，旧版服务端照常运行。
-- `c-unknown` 只是对外 JSON 里「本版不认识的贡献装饰」的写法，不得入库。
-- 商品与成交记录的图标列本来就没有枚举约束，贡献图标 `c-<id>` 无需改动。
ALTER TABLE buildings DROP CONSTRAINT buildings_kind_check,
    ADD CONSTRAINT buildings_kind_check CHECK (kind IN (
        'home', 'tree', 'shop', 'windmill', 'barn', 'greenhouse', 'clocktower',
        'well', 'gazebo', 'bench', 'lamp', 'planter',
        'desk', 'studio', 'fountain', 'fruitstall', 'mailbox', 'maple', 'signpost', 'mushrooms',
        'lighthouse', 'boathouse', 'fishstall', 'fishcrate', 'lifebuoy',
        'launchpad'
    ) OR (kind ~ '^c-[a-z][a-z0-9-]{2,23}$' AND kind <> 'c-unknown'));
