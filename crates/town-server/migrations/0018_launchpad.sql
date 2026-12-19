ALTER TABLE buildings DROP CONSTRAINT buildings_kind_check,
    ADD CONSTRAINT buildings_kind_check CHECK (kind IN (
        'home', 'tree', 'shop', 'windmill', 'barn', 'greenhouse', 'clocktower',
        'well', 'gazebo', 'bench', 'lamp', 'planter',
        'desk', 'studio', 'fountain', 'fruitstall', 'mailbox', 'maple', 'signpost', 'mushrooms',
        'lighthouse', 'boathouse', 'fishstall', 'fishcrate', 'lifebuoy',
        'launchpad'
    ));
