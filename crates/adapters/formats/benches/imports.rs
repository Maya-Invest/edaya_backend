//! Run with cargo bench -p edaya-formats --bench imports.
//! Build inputs and decode the export envelope outside the timed loops.
use base64::{Engine, engine::general_purpose::STANDARD};
use edaya_formats::{parse, serialize};
use serde_json::{Value, json};
use std::{hint::black_box, time::Instant};

fn measure<T>(label: &str, mut run: impl FnMut() -> T) {
    let mut samples = [0; 9];
    for sample in &mut samples {
        let start = Instant::now();
        black_box(run());
        *sample = start.elapsed().as_micros();
    }
    samples.sort_unstable();
    println!("{label}: {} µs (median)", samples[4]);
}

fn main() {
    for (format, count) in [("csv", 10_000), ("xlsx", 2_000)] {
        let mut input = json!({"format":format, "fileName":"students", "headers":["identifier","first_name","last_name","notes","class_name","is_repeating"]});
        input["rows"] = Value::Array(
            (0..count)
                .map(|i| {
                    json!([
                        format!("E{i:05}"),
                        "Élise",
                        "Kouamé",
                        "A & B; \"notes\"",
                        "6A",
                        i % 2 == 0
                    ])
                })
                .collect(),
        );
        let file = serialize(&input).unwrap();
        let bytes = STANDARD.decode(file["base64"].as_str().unwrap()).unwrap();
        let xlsx = format == "xlsx";
        let parsed = parse(xlsx, &bytes).unwrap();
        assert_eq!(parsed["headers"], input["headers"]);
        assert_eq!(parsed["rows"].as_array().unwrap().len(), count);
        println!("{format}: {count} rows, {} bytes", bytes.len());
        measure("parse", || parse(xlsx, black_box(&bytes)).unwrap());
        measure("serialize", || serialize(black_box(&input)).unwrap());
    }
}
