use super::*;

// One grayscale pixel with an alpha channel. The actual PNG decoder runs on both hosts.
fn png() -> Vec<u8> {
    data_encoding::BASE64.decode(b"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=").unwrap()
}
fn request(id: &str, bytes: &[u8]) -> Value {
    json!({"attachmentId":id,"fileName":"image.png","mimeType":"image/png","sizeBytes":bytes.len()})
}
fn complete_signature(s: &mut School, id: &str) -> Value {
    let grant = s.as_role(Teacher, CreateSignature, request(id, &png()));
    s.0.upload(&grant, &png());
    let answer = s.as_role(Teacher, FinishSignature, json!({"attachmentId":id}));
    assert_eq!(answer["signatureAttachmentId"], id);
    answer
}
#[test]
fn replacing_a_signature_preserves_the_new_one_on_stale_removal_and_replay() {
    scenario(|s| {
        s.fails(
            Staff,
            CreateSignature,
            request("one", &png()),
            Failure::Forbidden,
        );
        complete_signature(s, "one");
        let current = complete_signature(s, "two");
        s.restart();
        let replay = s.as_role(Teacher, FinishSignature, json!({"attachmentId":"two"}));
        assert_eq!(replay, current);
        let clear = json!({"requestId":"clear","attachmentId":"two"});
        s.fails(
            Teacher,
            ClearSignature,
            json!({"requestId":"old","attachmentId":"one"}),
            Failure::Conflict("TEACHER_SIGNATURE_CHANGED".into()),
        );
        assert!(
            s.as_role(Teacher, ClearSignature, clear.clone())["signatureAttachmentId"].is_null()
        );
        complete_signature(s, "three");
        let kept = s.as_role(Teacher, ClearSignature, clear);
        assert_eq!(kept["signatureAttachmentId"], "three");
        kept["signatureAttachmentId"].clone()
    })
}
#[test]
fn corrupt_or_oversized_signatures_cannot_replace_the_published_signature() {
    scenario(|s| {
        complete_signature(s, "valid");
        let mut oversized = png();
        oversized[16..20].copy_from_slice(&1025u32.to_be_bytes());
        let mut animated = png();
        animated[37..41].copy_from_slice(b"acTL");
        let mut broken = png();
        broken[29] ^= 1;
        for (id, bytes) in [
            ("short", png()[..24].to_vec()),
            ("dimensions", oversized),
            ("animation", animated),
            ("crc", broken),
            ("trailing", [png(), vec![1]].concat()),
        ] {
            let grant = s.as_role(Teacher, CreateSignature, request(id, &bytes));
            s.0.upload(&grant, &bytes);
            s.fails(
                Teacher,
                FinishSignature,
                json!({"attachmentId":id}),
                Failure::Conflict("ATTACHMENT_CONTENT_INVALID".into()),
            );
        }
        let current = s.as_role(Teacher, FinishSignature, json!({"attachmentId":"valid"}));
        assert_eq!(current["signatureAttachmentId"], "valid");
        current["signatureAttachmentId"].clone()
    })
}
#[test]
fn branding_is_bound_to_the_original_purpose_and_cannot_be_republished_after_removal() {
    scenario(|s| {
        let mut intent = request("brand", &png());
        intent["purpose"] = json!("school.logo");
        s.fails(Guardian, CreateAsset, intent.clone(), Failure::Forbidden);
        let grant = s.ok(CreateAsset, intent.clone());
        assert_eq!(
            grant["storageKey"],
            s.ok(CreateAsset, intent.clone())["storageKey"]
        );
        intent["purpose"] = json!("school.stamp");
        s.conflict(CreateAsset, intent, "ATTACHMENT_UPLOAD_CONFLICT");
        s.0.upload(&grant, &png());
        let mut finish = json!({"id":"brand","schoolId":"eden","ownerKind":"school","ownerId":"eden",
            "fileName":"image.png","sizeBytes":png().len(),"storageKey":grant["storageKey"],"mimeType":"image/png","purpose":"school.stamp"});
        s.conflict(FinishAsset, finish.clone(), "ATTACHMENT_UPLOAD_CONFLICT");
        finish["purpose"] = json!("school.logo");
        let file = s.ok(FinishAsset, finish.clone());
        assert_eq!(
            file["checksum"],
            edaya_identity::services::crypto::sha(png())
        );
        s.restart();
        assert_eq!(s.ok(FinishAsset, finish.clone()), file);
        let clear = json!({"purpose":"school.logo"});
        s.fails(Teacher, ClearAsset, clear.clone(), Failure::Forbidden);
        assert!(s.ok(ClearAsset, clear)["logoAttachmentId"].is_null());
        s.conflict(FinishAsset, finish, "ATTACHMENT_UPLOAD_RESULT_UNAVAILABLE");
        file["checksum"].clone()
    })
}
