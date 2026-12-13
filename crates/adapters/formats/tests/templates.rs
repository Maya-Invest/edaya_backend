use edaya_formats::print::html;
use serde_json::{Value, json};

#[test]
fn every_catalog_template_renders_with_the_shared_layout() {
    let catalog: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../data/catalogs/document-templates.json"
    ))
    .unwrap();
    assert!(!catalog.is_empty());
    for template in catalog {
        let key = template["templateKey"].as_str().unwrap();
        let locales = template["locales"].as_array().unwrap();
        assert!(!locales.is_empty(), "{key} has no locales");
        for locale in locales {
            let data = json!({
                "document": {"templateKey": key, "locale": locale, "title": "A & B", "number": "42"},
                "facts": {"studentName": "<Name>"}
            });
            let page =
                html(&data).unwrap_or_else(|| panic!("Missing renderer for {key} in {locale}"));
            assert!(page.contains("<h1>A &amp; B</h1>"));
            assert!(page.contains("&lt;Name&gt;"));
            assert!(page.ends_with("</footer></body></html>"));
        }
    }
}

#[test]
fn unknown_templates_produce_no_document() {
    let data = json!({"document": {"templateKey": "unknown.v1"}});
    assert_eq!(html(&data), None);
}

#[test]
fn attendance_rows_preserve_escaped_order_duplicates_and_labels() {
    let data = json!({
        "document":{"templateKey":"attendance-sheet.v1","locale":"en"},
        "facts":{"studentName":"Élève","matricule":"42","classLabel":"4B","names":["A","<B>","A"]}
    });
    let page = html(&data).unwrap();
    assert!(page.contains("<h2>Élève 42 4B</h2>"));
    assert!(page.contains(concat!(
        "<tr><td>#</td><td>Student</td><td>Present</td><td>Absent</td></tr>",
        "<tr><td>1</td><td>&lt;B&gt;</td><td>☐</td><td>☐</td></tr>",
        "<tr><td>2</td><td>A</td><td>☐</td><td>☐</td></tr>",
        "<tr><td>3</td><td>A</td><td>☐</td><td>☐</td></tr>"
    )));
}

#[test]
fn large_inline_images_keep_attribute_escaping_and_exclude_external_links() {
    let data = json!({
        "document":{"templateKey":"student-id-card.v1","locale":"fr"},
        "assets":{
            "photoUrl":format!("data:image/jpeg;base64,{}\"><script>&'", "AAAA".repeat(256)),
            "logoUrl":"https://example.test/logo.jpg",
            "stampUrl":"data:image/svg+xml;base64,unsafe",
            "signatureUrl":"data:image/png;base64,AAAA"
        }
    });
    let page = html(&data).unwrap();
    assert!(page.contains("&quot;&gt;&lt;script&gt;&amp;&#39;"));
    assert!(page.contains(r#"<img alt="" src="data:image/png;base64,AAAA">"#));
    assert!(
        !page.contains("<script>") && !page.contains("example.test") && !page.contains("svg+xml")
    );
}
