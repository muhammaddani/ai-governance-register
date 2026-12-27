//! Replay of exported audit packages.

mod common;

use ai_governance_register::{
    audit, fixtures,
    model::{Action, Area, AuditBundle, Control, Impact, Influence, Risk, Status},
};
use common::{CONTROLS, History, NOW, STATUSES, add, approve, high_risk, owner, reviewer};
use serde_json::{Value, json};
use time::Duration;

/// Uses every kind of action. Event `n` in the package has revision `n + 1`.
fn full_history() -> History {
    let note = || "Alasan keputusan.".to_owned();
    let mut edited = high_risk();
    edited.purpose = "Merangkum dokumen pelanggan.".into();
    let history = History::new(high_risk())
        .act(&owner(), add(Control::Evaluation))
        .act(&owner(), Action::Edit { fields: edited })
        .act(&owner(), Action::Submit)
        .act(&reviewer(), Action::RequestChanges { note: note() })
        .act(&owner(), add(Control::Evaluation))
        .act(
            &owner(),
            Action::WithdrawEvidence {
                index: 0,
                note: note(),
            },
        );
    CONTROLS
        .into_iter()
        .fold(history, |history, control| {
            history.act(&owner(), add(control))
        })
        .act(&owner(), Action::Submit)
        .act(&reviewer(), approve("2027-03-27"))
        .act(&reviewer(), Action::Reopen { note: note() })
        .act(&reviewer(), approve("2027-06-27"))
        .act(&reviewer(), Action::Retire { note: note() })
}

fn package(history: History) -> Value {
    json!(AuditBundle::new(history.case, history.audit))
}

fn verify(package: &Value) -> anyhow::Result<audit::Verification> {
    audit::verify(&serde_json::from_value::<AuditBundle>(package.clone())?)
}

#[test]
fn unmodified_histories_are_verified_after_a_json_round_trip() {
    for status in STATUSES {
        let history = History::reaching(status);
        let events = history.audit.len();
        let report = verify(&package(history)).unwrap();
        assert_eq!(report.case_id, 7);
        assert_eq!(report.final_status, status);
        assert_eq!(report.revisions_checked, events);
        assert_eq!(report.risk, Risk::High);
        assert!(report.impact_assessed);
    }
    let report = verify(&package(full_history())).unwrap();
    assert_eq!(report.final_status, Status::Retired);
    assert_eq!(report.revisions_checked, 15);
}

/// Exported by the release before the impact questions, with the same actions as `full_history`.
fn version_1_package() -> Value {
    serde_json::from_str(include_str!("data/package-v1.json")).unwrap()
}

#[test]
fn packages_from_before_the_impact_questions_are_still_verified() {
    let package = version_1_package();
    assert_eq!(package["schema_version"], 1);
    let report = verify(&package).unwrap();
    assert_eq!(report.revisions_checked, 15);
    assert_eq!(report.final_status, Status::Retired);
    assert_eq!(report.risk, Risk::High);
    assert!(!report.impact_assessed);

    let mut tampered = package.clone();
    tampered["audit"][11]["note"] = json!("Catatan lain.");
    tampered["audit"][11]["actor"]["role"] = json!("auditor");
    assert!(verify(&tampered).is_err());
}

#[test]
fn an_older_case_can_be_continued_with_the_new_questions() {
    let mut older = version_1_package();
    // The state after the reviewer asked for changes, at revision 5.
    older["audit"].as_array_mut().unwrap().truncate(5);
    older["case"]["revision"] = json!(5);
    older["case"]["status"] = json!("changes_requested");
    older["case"]["evidence"] = json!([]);
    older["case"]["updated_at"] = older["audit"][4]["at"].clone();
    assert!(!verify(&older).unwrap().impact_assessed);

    let AuditBundle { case, audit, .. } = serde_json::from_value(older).unwrap();
    let mut answered = case.fields.clone();
    answered.impact = Some(Impact {
        area: Area::Employment,
        influence: Influence::Influences,
        vulnerable_groups: false,
    });
    let history = History { case, audit }
        .act(&owner(), Action::Edit { fields: answered })
        .act(&owner(), Action::Submit);
    let report = verify(&package(history)).unwrap();
    assert!(report.impact_assessed);
    assert_eq!(report.revisions_checked, 7);
}

#[test]
fn removing_every_impact_answer_is_visible_in_the_report() {
    let mut stripped = package(History::reaching(Status::InReview));
    stripped["case"]["fields"]["impact"] = Value::Null;
    stripped["audit"][0]["fields"]["impact"] = Value::Null;
    assert!(!verify(&stripped).unwrap().impact_assessed);
}

#[test]
fn demo_cases_have_a_verifiable_history() {
    let records = fixtures::seeded(NOW).unwrap();
    assert_eq!(records.len(), 4);
    for record in records {
        audit::verify(&AuditBundle::new(record.case, record.audit)).unwrap();
    }
}

#[test]
fn modified_packages_are_refused() {
    type Change = fn(&mut Value);
    let changes: [(&str, Change); 34] = [
        ("unknown format version", |p| p["schema_version"] = json!(3)),
        ("older format version", |p| p["schema_version"] = json!(1)),
        ("final impact", |p| {
            p["case"]["fields"]["impact"]["area"] = json!("employment")
        }),
        ("impact in the last edit", |p| {
            p["audit"][2]["fields"]["impact"]["influence"] = json!("decides")
        }),
        ("impact removed by an edit", |p| {
            p["audit"][2]["fields"]["impact"] = Value::Null;
            p["case"]["fields"]["impact"] = Value::Null;
        }),
        ("risk", |p| p["risk"] = json!("low")),
        ("case number zero", |p| p["case"]["id"] = json!(0)),
        ("final status", |p| p["case"]["status"] = json!("approved")),
        ("final revision", |p| p["case"]["revision"] = json!(14)),
        ("final fields", |p| {
            p["case"]["fields"]["data_class"] = json!("public")
        }),
        ("final evidence", |p| {
            p["case"]["evidence"].as_array_mut().unwrap().pop();
        }),
        ("owner", |p| {
            p["case"]["owner"]["username"] = json!("orang-lain")
        }),
        ("review date", |p| {
            p["case"]["review_on"] = json!("2027-12-31")
        }),
        ("last change time", |p| {
            p["case"]["updated_at"] = json!("2026-12-28T09:00:00Z")
        }),
        ("empty history", |p| p["audit"] = json!([])),
        ("first event removed", |p| {
            p["audit"].as_array_mut().unwrap().remove(0);
        }),
        ("middle event removed", |p| {
            p["audit"].as_array_mut().unwrap().remove(5);
        }),
        ("last event removed", |p| {
            p["audit"].as_array_mut().unwrap().pop();
        }),
        ("events swapped", |p| {
            p["audit"].as_array_mut().unwrap().swap(7, 8)
        }),
        ("event repeated", |p| {
            let event = p["audit"][8].clone();
            p["audit"].as_array_mut().unwrap().insert(8, event);
        }),
        ("event revision", |p| p["audit"][3]["revision"] = json!(5)),
        ("unknown action", |p| {
            p["audit"][3]["action"] = json!("deleted")
        }),
        ("approval by an auditor", |p| {
            p["audit"][11]["actor"]["role"] = json!("auditor")
        }),
        ("approval by the owner", |p| {
            p["audit"][11]["actor"] = p["audit"][0]["actor"].clone()
        }),
        ("event status", |p| {
            p["audit"][3]["previous_status"] = json!("changes_requested")
        }),
        ("reason removed", |p| p["audit"][11]["note"] = Value::Null),
        ("reason added where none belongs", |p| {
            p["audit"][3]["note"] = json!("Disetujui lisan.")
        }),
        ("review date in the past", |p| {
            p["audit"][11]["review_on"] = json!("2026-12-01")
        }),
        ("withdrawn evidence", |p| {
            p["audit"][6]["evidence"]["reference"] = json!("DOK-2")
        }),
        ("evidence index", |p| {
            p["audit"][6]["evidence_index"] = json!(4)
        }),
        ("event time", |p| p["audit"][3]["at"] = json!("kemarin")),
        ("approval before the submission", |p| {
            p["audit"][11]["at"] = json!("2026-12-27T09:09:59Z")
        }),
        ("event moved past the next one", |p| {
            p["audit"][3]["at"] = json!("2027-12-27T09:00:00Z")
        }),
        ("approval by the owner as a reviewer", |p| {
            p["audit"][11]["actor"]["username"] = p["audit"][0]["actor"]["username"].clone()
        }),
    ];
    let original = package(full_history());
    for (name, change) in changes {
        let mut package = original.clone();
        change(&mut package);
        assert_ne!(package, original, "{name} changed nothing");
        assert!(verify(&package).is_err(), "{name} was not noticed");
    }
}

#[test]
fn a_history_out_of_order_is_reported_by_revision() {
    let mut package = package(History::reaching(Status::Approved));
    package["audit"][5]["at"] = json!("2026-12-26T09:00:00Z");
    let error = verify(&package).err().expect("the history was accepted");
    assert_eq!(
        error.to_string(),
        "Waktu revisi 6 lebih awal dari revisi sebelumnya."
    );
}

#[test]
fn a_clock_that_was_set_back_does_not_break_the_history() {
    let History {
        mut case,
        mut audit,
    } = History::reaching(Status::InReview);
    let submitted_at = case.updated_at.clone();
    let earlier = NOW - Duration::days(1);
    let event = case
        .apply(&reviewer(), case.revision, approve("2027-03-27"), earlier)
        .unwrap();
    assert_eq!(event.at, submitted_at);
    assert_eq!(case.updated_at, submitted_at);
    audit.push(event);
    verify(&package(History { case, audit })).unwrap();
}

#[test]
fn an_approval_without_the_required_evidence_is_refused() {
    // Consistent numbering and final state, as a careful forger would leave them.
    let mut forged = package(History::reaching(Status::Approved));
    let audit = forged["audit"].as_array_mut().unwrap();
    audit.drain(1..4);
    for (index, event) in audit.iter_mut().enumerate() {
        event["revision"] = json!(index + 1);
    }
    forged["case"]["evidence"] = json!([]);
    forged["case"]["revision"] = json!(3);
    let error = verify(&forged).err().expect("the approval was accepted");
    assert!(format!("{error:#}").contains("Lengkapi bukti kontrol"));
}
