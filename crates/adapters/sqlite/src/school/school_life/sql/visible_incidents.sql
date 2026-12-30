SELECT doc FROM incidents WHERE
    (class IN (SELECT value FROM json_each(?1)) OR (class IS NULL AND ?2 = '1'))
