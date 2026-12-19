ALTER TABLE buildings DROP CONSTRAINT buildings_kind_check,
    ADD CONSTRAINT buildings_kind_check CHECK (kind IN (
        'home', 'tree', 'shop', 'windmill', 'barn', 'greenhouse', 'clocktower',
        'well', 'gazebo', 'bench', 'lamp', 'planter'
    ));

CREATE UNIQUE INDEX buildings_one_landmark ON buildings (island_id, kind)
    WHERE kind IN ('windmill', 'barn', 'greenhouse', 'clocktower');
