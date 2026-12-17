use super::*;

fn bill(s: &mut School) -> Value {
    s.enroll();
    s.ok(CreateFee,json!({"id":"fee","name":"Bus","defaultPrice":501,"currency":"XOF","academicYearId":"y1",
        "billingTerms":{"kind":"one_time","installments":[{"label":"First","percentage":50,"dueDate":"2026-09-01T00:00:00Z"},{"label":"Second","percentage":50,"dueDate":"2027-02-01T00:00:00Z"}]},"status":"active"}));
    let request = json!({"id":"bus","studentIds":["s1"],"catalogServiceId":"fee"});
    let rows = s.ok(Subscribe, request.clone());
    assert_eq!(s.ok(Subscribe, request), rows);
    let charge = s.ok(Charge, json!({"enrollmentId":rows[0]["id"]}));
    assert_eq!(charge["expectedAmount"], 501);
    charge["id"].clone()
}

#[test]
fn cancelling_a_service_requires_cancelling_the_unpaid_charge_first() {
    scenario(|s| {
        let id = bill(s);
        let withdrawal = json!({"enrollmentId":id,"reason":"Bus no longer needed"});
        s.conflict(Withdraw, withdrawal.clone(), "ENROLLMENT_HAS_CHARGE");
        let cancel = json!({"chargeId":id,"requestId":"void","reason":"Cancelled route"});
        let void = s.ok(VoidCharge, cancel.clone());
        assert_eq!(void["status"], "cancelled");
        s.restart();
        assert_eq!(s.ok(VoidCharge, cancel), void);
        let retired = s.ok(Withdraw, withdrawal.clone());
        assert_eq!(s.ok(Withdraw, withdrawal), retired);
        assert_eq!(retired["status"], "cancelled");
        s.conflict(
            Adjust,
            json!({"chargeId":id,"requestId":"after","reason":"Late","adjustmentAmount":5}),
            "CANCELLED_CHARGE_ADJUSTMENT",
        );
        json!([void["status"], retired["status"]])
    })
}
#[test]
fn reductions_cannot_erase_paid_amounts_and_a_waiver_settles_only_the_remainder() {
    scenario(|s| {
        let id = bill(s);
        let mut pay = payment();
        pay["allocation"] = json!({"mode":"fifo"});
        s.ok(Pay, pay);
        assert_eq!(s.balance("y1"), 0);
        s.conflict(
            VoidCharge,
            json!({"chargeId":id,"reason":"Cancel","requestId":"cancel"}),
            "CHARGE_HAS_ACTIVE_ALLOCATIONS",
        );
        let mut adjust = json!({"chargeId":id,"reason":"Sibling discount","requestId":"discount","adjustmentAmount":202});
        s.conflict(Adjust, adjust.clone(), "ADJUSTMENT_BELOW_SETTLEMENT");
        adjust["adjustmentAmount"] = json!(101);
        let discounted = s.ok(Adjust, adjust.clone());
        assert_eq!(s.ok(Adjust, adjust.clone()), discounted);
        adjust["requestId"] = json!("duplicate");
        s.conflict(Adjust, adjust, "ALREADY_ADJUSTED_CHARGE");
        let waive = json!({"chargeId":id,"requestId":"waive","reason":"Scholarship"});
        let settled = s.ok(Waive, waive.clone());
        assert_eq!(settled["status"], "paid");
        assert_eq!(settled["waiverAmount"], 100);
        assert_eq!(settled["allocatedAmount"], 300);
        assert_eq!(settled["adjustmentAmount"], 101);
        s.restart();
        assert_eq!(s.ok(Waive, waive), settled);
        json!([
            settled["allocatedAmount"],
            settled["waiverAmount"],
            settled["status"]
        ])
    })
}
#[test]
fn configuration_rejects_ownership_bypass_and_currency_changes_after_billing() {
    scenario(|s| {
        bill(s);
        let name = json!({"schoolId":"eden","name":"  Central  ","country":"CI","city":" Abidjan ","timeZone":"Africa/Abidjan","schoolCode":" C1 ","issuingName":"Central School","postalAddress":"  ","email":"desk@example.test","phone":"+12345678901"});
        s.fails(Teacher, Configure, name.clone(), Failure::Forbidden);
        let profile = s.ok(Configure, name);
        assert_eq!(profile["city"], "Abidjan");
        assert!(profile["postalAddress"].is_null());
        for key in ["ownerSubjectId", "pendingOwnerStaffId"] {
            s.conflict(
                Configure,
                json!({"schoolId":"eden",key:"somebody"}),
                "SCHOOL_OWNER_COMMAND_REQUIRED",
            );
        }
        s.conflict(
            Configure,
            json!({"schoolId":"eden","financeCurrency":"USD","name":"Uncommitted"}),
            "SCHOOL_CURRENCY_LOCKED",
        );
        let checked = s.ok(
            Configure,
            json!({"schoolId":"eden","financeCurrency":"XOF"}),
        );
        assert_eq!(checked["name"], "Central");
        assert_eq!(checked["financeCurrency"], "XOF");
        json!([checked["name"], checked["schoolCode"], checked["city"]])
    })
}
