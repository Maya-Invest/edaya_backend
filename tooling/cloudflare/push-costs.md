# Push preparation costs

After installing the [Worker prerequisites](../../README.md#development), run from the backend root.

```sh
cargo xtask build fixtures
node tooling/cloudflare/push-test.mjs
node tooling/cloudflare/push-reuse-test.mjs
```

Both fixtures intercept every outbound request in Miniflare and generate disposable keys. The first runs the Rust Worker through School announcements, the queue and the persisted delivery state. Its OAuth stub counts verified signed assertions. The current Rust adapter signs once per assertion. One cold request, four sequential warm requests and four concurrent announcements produced 1, 4 and 4 assertions respectively, with one token request and one FCM send per assertion. Concurrent publication leaves delivery scheduling to the queue.

The second fixture compares two modes of a disposable JavaScript Worker. Both use Web Crypto and count signing operations directly. Only the reuse mode retains a grant across requests. Each row below uses identical inputs in both modes. Each OAuth request costs one signature. Counts are exact for this workload.

| Seconds from start | Workload | Fresh OAuth | Reuse OAuth | FCM sends in each mode |
| --- | --- | ---: | ---: | ---: |
| 0 | Cold | 1 | 1 | 1 |
| 1 | Four sequential requests | 4 | 0 | 4 |
| 2 | Four concurrent deliveries in one batch | 4 | 0 | 4 |
| 3539 | 61 seconds remaining | 1 | 0 | 1 |
| 3540 | Four deliveries at refresh | 4 | 1 | 4 |
| 3541–3543 | Change project, issuer and RSA key separately | 3 | 3 | 3 |
| 3544 | Warm rotated key | 1 | 0 | 1 |
| 7083 | Refresh returns 503 for a batch of four | 4 | 1 | 0 |
| 7093 | Explicit retry of those four deliveries | 4 | 1 | 4 |
| 7094 | One lost response after submission | 1 | 0 | 1 |
| 10633 | Four independent requests at refresh | 4 | 4 | 4 |
| Total | 31 attempts | 31 | 11 | 27 |

The fake clock advances in seconds. A 3,600-second grant becomes unusable 60 seconds early. The cache key includes project, issuer and public RSA components so replacement of the key alone forces refresh. The provider checks each submitted grant and delivery ID. All four requests affected by the failed refresh returned retry while the previous grant still had 60 seconds left. Both modes recorded 26 acceptances and one uncertain submission. The separate Rust test verifies that recovery leaves uncertain work closed.

**Defer production caching.** Reuse saved 20 calls and signatures in this example. Deliveries in one event shared a refresh, but four independent events needed four calls when the stub held replies until all four arrived. Only completed grants cross events. Isolate turnover and real traffic determine how often grants are warm. The fixture cannot establish hosted latency or savings. Rotation separates identities but does not evict older entries. Revocation or restoring an older key could expose a retained grant before its refresh deadline. Revisit with evidence of repeated requests per isolate, a bounded eviction and invalidation policy and tests for revocation during refresh.
