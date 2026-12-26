WITH heads AS (
    SELECT event, destination, stream, generation, serial, due, claim
    FROM object_outbox AS o
    WHERE o.delivered IS NULL AND o.due IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM object_outbox AS prior
        WHERE prior.destination = o.destination AND prior.stream = o.stream
          AND prior.generation = o.generation AND prior.serial < o.serial
          AND prior.delivered IS NULL
    )
)
