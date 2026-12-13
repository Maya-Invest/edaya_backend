// Exercise the same producer/consumer pair locally, with no remote queue access.
export function queueOptions(config) {
  const [consumer] = config.queues.consumers
  return {
    queueProducers: Object.fromEntries(
      config.queues.producers.map((p) => [p.binding, p.queue]),
    ),
    queueConsumers: {
      [consumer.queue]: {
        maxBatchSize: consumer.max_batch_size,
        maxBatchTimeout: consumer.max_batch_timeout,
        maxRetries: consumer.max_retries,
        retryDelay: consumer.retry_delay,
        deadLetterQueue: consumer.dead_letter_queue,
      },
    },
  }
}
