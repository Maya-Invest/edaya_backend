//! One isolated store per fixture timeline. Only the physical adapter differs.
#[path = "contracts/replay.rs"]
mod replay;
use edaya_foundation::FixtureSql;
use edaya_sqlite::Store;

fn replay(id: &str, count: usize) {
    let statuses = replay::contracts(Some(id), |tx, req, now, methods| {
        let repo = Store::open(FixtureSql(tx), &req.school).unwrap();
        Some(edaya_http::with_delivery(
            &repo,
            req,
            now,
            Some(replay::SECRET),
            methods,
        ))
    });
    assert_eq!(statuses.len(), count, "{id}");
    edaya_foundation::observe(serde_json::json!(statuses));
}

macro_rules! timeline {
    ($case:ident,$id:literal,$count:literal) => {
        #[edaya_foundation::scenario]
        fn $case() {
            replay($id, $count)
        }
    };
}

timeline!(platform_requests, "0-platform", 182);

timeline!(school_requests, "0-eden", 1531);

timeline!(other_school_requests, "0-other", 16);

timeline!(registered_school_requests, "0-sch1", 102);

timeline!(
    new_school_requests,
    "0-11fa5beb-736d-443d-8554-b2f8c220c641",
    8
);

timeline!(
    provisioned_school_requests,
    "0-7baf7f0a-24d7-434a-be29-80dd20988a01",
    34
);

timeline!(phone_platform_requests, "1-platform", 3);

timeline!(phone_school_requests, "1-eden", 19);

timeline!(reopened_school_requests, "2-eden", 13);
