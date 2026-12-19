ALTER TABLE buildings DROP CONSTRAINT buildings_kind_check,
    ADD CONSTRAINT buildings_kind_check CHECK (kind IN (
        'home', 'tree', 'shop', 'windmill', 'barn', 'greenhouse', 'clocktower',
        'well', 'gazebo', 'bench', 'lamp', 'planter',
        'desk', 'studio', 'fountain', 'fruitstall', 'mailbox', 'maple', 'signpost', 'mushrooms',
        'lighthouse', 'boathouse', 'fishstall', 'fishcrate', 'lifebuoy'
    ));

CREATE UNIQUE INDEX buildings_one_harbor_landmark ON buildings (island_id, kind)
    WHERE kind IN ('lighthouse', 'boathouse', 'fishstall');
