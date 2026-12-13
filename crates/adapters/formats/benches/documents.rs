//! Run with cargo bench -p edaya-formats --bench documents.
//! Prepare the inputs once. Report HTML size and output buffer capacity separately.
use edaya_formats::print::html;
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

fn measure(template: &str, facts: Value, assets: Value) {
    let data = json!({
        "document": {"templateKey": template, "locale": "fr", "title": "A & B"},
        "facts": facts,
        "assets": assets,
    });
    let page = html(&data).unwrap();
    let mut samples = [0; 9];
    for sample in &mut samples {
        let start = Instant::now();
        for _ in 0..50 {
            black_box(html(black_box(&data)).unwrap());
        }
        *sample = start.elapsed().as_nanos() / 50;
    }
    samples.sort_unstable();
    println!(
        "{template}: {} ns/render (median), {} HTML bytes, {} buffer bytes",
        samples[samples.len() / 2],
        page.len(),
        page.capacity()
    );
}

fn main() {
    let names = (1..=1000)
        .rev()
        .map(|n| format!("Élève {n:04} & famille"))
        .collect::<Vec<_>>();
    measure("attendance-sheet.v1", json!({"names":names}), json!({}));
    let sessions = vec![
        json!({"startsAt":"2026-09-01T08:30:00Z","classLabel":"4B","displayLabel":"Arts & sciences"});
        500
    ];
    measure(
        "class-timetable.v1",
        json!({"sessions":sessions}),
        json!({}),
    );
    let photo = format!("data:image/jpeg;base64,{}", "AAAA".repeat(65536));
    measure(
        "student-id-card.v1",
        json!({"studentName":"<Élève>"}),
        json!({"photoUrl":photo}),
    );
}
