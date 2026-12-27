//! Risk, permission, and approval rules.

mod common;

use ai_governance_register::model::{
    Action, Actor, Area, Automation, Case, Control, DataClass, DomainError, Impact, Influence,
    RequestFields, Risk, Role, Status,
};
use anyhow::Result;
use common::{
    CONTROLS, History, NOW, STATUSES, actor, add, approve, fields, high_risk, owner, reviewer,
};

const ACTIONS: [&str; 9] = [
    "edit",
    "add_evidence",
    "withdraw_evidence",
    "submit",
    "request_changes",
    "approve",
    "reject",
    "reopen",
    "retire",
];

/// The named action with valid input. `edit` changes the title only, so evidence is kept.
fn action(name: &str, note: &str) -> Action {
    let note = note.to_owned();
    match name {
        "edit" => Action::Edit {
            fields: RequestFields {
                title: "Judul baru".into(),
                ..high_risk()
            },
        },
        "add_evidence" => add(Control::Evaluation),
        "withdraw_evidence" => Action::WithdrawEvidence { index: 0, note },
        "submit" => Action::Submit,
        "request_changes" => Action::RequestChanges { note },
        "approve" => Action::Approve {
            note,
            review_on: "2027-03-27".into(),
        },
        "reject" => Action::Reject { note },
        "reopen" => Action::Reopen { note },
        "retire" => Action::Retire { note },
        _ => unreachable!("unknown action {name}"),
    }
}

/// Applies an action that must be refused, and checks that the refusal changed nothing.
fn refused(case: &mut Case, actor: &Actor, revision: u64, action: Action) -> DomainError {
    let before = case.clone();
    let error = case.apply(actor, revision, action, NOW).unwrap_err();
    assert_eq!(*case, before, "a refused action changed the case");
    error.downcast().unwrap()
}

fn assert_invalid<T>(result: Result<T>, context: &str) {
    let error = result.err().unwrap_or_else(|| panic!("{context} accepted"));
    assert!(
        matches!(error.downcast_ref(), Some(DomainError::Invalid(_))),
        "{context}: {error}"
    );
}

#[test]
fn data_class_and_automation_determine_risk_and_controls() {
    use Automation::{Advice, ExternalAction};
    use DataClass::{Internal, Public, Restricted};

    let medium = &CONTROLS[..1];
    for (data_class, automation, risk, controls) in [
        (Public, Advice, Risk::Low, &[][..]),
        (Internal, Advice, Risk::Medium, medium),
        (Restricted, Advice, Risk::High, &CONTROLS[..]),
        (Public, ExternalAction, Risk::High, &CONTROLS[..]),
        (Internal, ExternalAction, Risk::High, &CONTROLS[..]),
        (Restricted, ExternalAction, Risk::High, &CONTROLS[..]),
    ] {
        let request = fields(data_class, automation);
        let context = format!("{data_class:?} + {automation:?}");
        assert_eq!(request.risk(), risk, "{context}");
        assert_eq!(request.required_controls(), controls, "{context}");
    }
}

fn every_impact() -> Vec<Impact> {
    let mut all = Vec::new();
    for area in [
        Area::General,
        Area::Employment,
        Area::Education,
        Area::CreditAndInsurance,
        Area::HealthAndPublicServices,
        Area::Biometrics,
        Area::CriticalInfrastructure,
        Area::JusticeAndDemocracy,
    ] {
        for influence in [Influence::None, Influence::Influences, Influence::Decides] {
            for vulnerable_groups in [false, true] {
                all.push(Impact {
                    area,
                    influence,
                    vulnerable_groups,
                });
            }
        }
    }
    all
}

#[test]
fn impact_on_people_determines_the_risk_of_harmless_data() {
    for impact in every_impact() {
        let expected = match (impact.area, impact.influence, impact.vulnerable_groups) {
            (Area::CriticalInfrastructure, _, _) => Risk::High,
            (Area::General, Influence::None, false) => Risk::Low,
            (Area::General, Influence::None, true) => Risk::Medium,
            (Area::General, _, false) => Risk::Medium,
            (Area::General, _, true) => Risk::High,
            (_, Influence::None, _) => Risk::Medium,
            (_, _, _) => Risk::High,
        };
        let request = RequestFields {
            impact: Some(impact.clone()),
            ..fields(DataClass::Public, Automation::Advice)
        };
        assert_eq!(request.risk(), expected, "{impact:?}");
    }
}

#[test]
fn impact_on_people_never_lowers_the_risk() {
    for data_class in [
        DataClass::Public,
        DataClass::Internal,
        DataClass::Restricted,
    ] {
        for automation in [Automation::Advice, Automation::ExternalAction] {
            let without = RequestFields {
                impact: None,
                ..fields(data_class, automation)
            };
            for impact in every_impact() {
                let with = RequestFields {
                    impact: Some(impact),
                    ..without.clone()
                };
                assert!(with.risk() >= without.risk(), "{with:?}");
            }
            assert_eq!(fields(data_class, automation).risk(), without.risk());
        }
    }
}

#[test]
fn new_cases_and_edits_must_state_the_impact() {
    let unanswered = RequestFields {
        impact: None,
        ..high_risk()
    };
    assert_invalid(Case::create(1, &owner(), unanswered.clone(), NOW), "create");
    for status in [Status::Draft, Status::ChangesRequested] {
        let mut case = History::reaching(status).case;
        let revision = case.revision;
        let edit = Action::Edit {
            fields: unanswered.clone(),
        };
        let error = refused(&mut case, &owner(), revision, edit);
        assert!(matches!(error, DomainError::Invalid(_)));
    }
}

#[test]
fn a_draft_from_before_the_impact_questions_needs_answers_first() {
    let mut case = History::reaching(Status::Draft).case;
    let answered = case.fields.clone();
    case.fields.impact = None;
    let revision = case.revision;
    let error = refused(&mut case, &owner(), revision, Action::Submit);
    assert!(matches!(error, DomainError::Invalid(_)));

    let unanswered = Action::Edit {
        fields: case.fields.clone(),
    };
    let error = refused(&mut case, &owner(), revision, unanswered);
    assert!(matches!(error, DomainError::Invalid(_)));

    let edit = Action::Edit { fields: answered };
    case.apply(&owner(), revision, edit, NOW).unwrap();
    assert_eq!(
        case.evidence.len(),
        3,
        "the answers alone discard no evidence"
    );
    case.apply(&owner(), case.revision, Action::Submit, NOW)
        .unwrap();
}

#[test]
fn every_role_can_only_take_its_own_actions_in_each_status() {
    let auditor = actor("auditor", Role::Auditor);
    // The role counts, not only the username of the case owner.
    let namesake = actor(&owner().username, Role::Auditor);
    for status in STATUSES {
        for user in [owner(), reviewer(), auditor.clone(), namesake.clone()] {
            for name in ACTIONS {
                let expected = match (user.role, status, name) {
                    (
                        Role::Requester,
                        Status::Draft | Status::ChangesRequested,
                        "edit" | "add_evidence" | "withdraw_evidence",
                    ) => Some(status),
                    (Role::Requester, Status::Draft | Status::ChangesRequested, "submit") => {
                        Some(Status::InReview)
                    }
                    (Role::Reviewer, Status::InReview, "request_changes") => {
                        Some(Status::ChangesRequested)
                    }
                    (Role::Reviewer, Status::InReview, "approve") => Some(Status::Approved),
                    (Role::Reviewer, Status::InReview, "reject") => Some(Status::Rejected),
                    (Role::Reviewer, Status::Approved, "reopen") => Some(Status::InReview),
                    (Role::Reviewer, Status::Approved, "retire") => Some(Status::Retired),
                    _ => None,
                };
                let context = format!("{:?} {name} in {status:?}", user.role);
                let mut case = History::reaching(status).case;
                assert_eq!(case.status, status);
                let revision = case.revision;
                let Some(next) = expected else {
                    let error = refused(&mut case, &user, revision, action(name, "Alasan."));
                    assert!(matches!(error, DomainError::Forbidden), "{context}");
                    continue;
                };
                let event = case
                    .apply(&user, revision, action(name, "Alasan."), NOW)
                    .unwrap_or_else(|error| panic!("{context}: {error}"));
                assert_eq!(case.status, next, "{context}");
                assert_eq!(case.revision, revision + 1, "{context}");
                assert_eq!(event.actor, user, "{context}");
                assert_eq!(event.previous_status, Some(status), "{context}");
                assert_eq!(event.status, next, "{context}");
                assert_eq!(event.revision, revision + 1, "{context}");
            }
        }
    }
}

#[test]
fn another_requester_cannot_see_or_change_the_case() {
    let stranger = actor("pengaju-lain", Role::Requester);
    for status in STATUSES {
        let mut case = History::reaching(status).case;
        assert!(!case.visible_to(&stranger));
        let revision = case.revision;
        for name in ACTIONS {
            let error = refused(&mut case, &stranger, revision, action(name, "Alasan."));
            assert!(
                matches!(error, DomainError::NotFound),
                "{name} in {status:?}"
            );
        }
    }
}

#[test]
fn nobody_decides_on_their_own_request() {
    let owner_as_reviewer = actor(&owner().username, Role::Reviewer);
    for status in STATUSES {
        let mut case = History::reaching(status).case;
        let revision = case.revision;
        for name in ACTIONS {
            let error = refused(
                &mut case,
                &owner_as_reviewer,
                revision,
                action(name, "Alasan."),
            );
            assert!(
                matches!(error, DomainError::Forbidden),
                "{name} in {status:?}"
            );
        }
    }
}

#[test]
fn only_a_requester_can_create_a_case() {
    for role in [Role::Reviewer, Role::Auditor] {
        let error = Case::create(1, &actor("staf", role), high_risk(), NOW).unwrap_err();
        assert!(matches!(error.downcast_ref(), Some(DomainError::Forbidden)));
    }
}

#[test]
fn approval_needs_evidence_for_every_required_control() {
    let submitted = |fields, evidence: &[Control]| {
        evidence
            .iter()
            .fold(History::new(fields), |history, control| {
                history.act(&owner(), add(*control))
            })
            .act(&owner(), Action::Submit)
            .case
    };
    let internal = || fields(DataClass::Internal, Automation::Advice);

    let mut incomplete = vec![
        submitted(high_risk(), &[]),
        submitted(internal(), &[]),
        submitted(internal(), &[Control::HumanOversight, Control::Evaluation]),
    ];
    for missing in CONTROLS {
        // Two items for one control do not make up for another control.
        let evidence: Vec<_> = CONTROLS
            .into_iter()
            .filter(|item| *item != missing)
            .collect();
        let case = submitted(high_risk(), &evidence.repeat(2));
        assert_eq!(case.missing_controls(), [missing]);
        incomplete.push(case);
    }
    for mut case in incomplete {
        let revision = case.revision;
        let error = refused(&mut case, &reviewer(), revision, approve("2027-03-27"));
        assert!(matches!(error, DomainError::Invalid(_)));
    }

    for mut case in [
        submitted(high_risk(), &CONTROLS),
        submitted(internal(), &[Control::DataProtection]),
        submitted(fields(DataClass::Public, Automation::Advice), &[]),
    ] {
        case.apply(&reviewer(), case.revision, approve("2027-03-27"), NOW)
            .unwrap();
        assert_eq!(case.status, Status::Approved);
    }
}

#[test]
fn changing_how_the_ai_is_used_discards_the_evidence() {
    type Change = fn(&mut RequestFields);
    let changes: [(&str, Change, bool); 7] = [
        ("title", |f| f.title = "Lain".into(), true),
        ("department", |f| f.department = "Lain".into(), true),
        ("system", |f| f.system = "Lain".into(), false),
        ("purpose", |f| f.purpose = "Lain".into(), false),
        ("data class", |f| f.data_class = DataClass::Internal, false),
        ("automation", |f| f.automation = Automation::Advice, false),
        (
            "impact",
            |f| f.impact.as_mut().unwrap().vulnerable_groups = true,
            false,
        ),
    ];
    for (name, change, kept) in changes {
        let mut case = History::reaching(Status::Draft).case;
        let mut proposed = case.fields.clone();
        change(&mut proposed);
        let edit = Action::Edit {
            fields: proposed.clone(),
        };
        let event = case.apply(&owner(), case.revision, edit, NOW).unwrap();
        assert_eq!(case.fields, proposed, "{name}");
        assert_eq!(event.fields, Some(proposed), "{name}");
        assert_eq!(case.evidence.len(), if kept { 3 } else { 0 }, "{name}");
        assert_eq!(event.note.is_none(), kept, "{name}");
    }
}

#[test]
fn reopening_or_retiring_ends_the_approval() {
    for name in ["reopen", "retire"] {
        let mut case = History::reaching(Status::Approved).case;
        assert_eq!(case.review_on.as_deref(), Some("2027-03-27"));
        let event = case
            .apply(&reviewer(), case.revision, action(name, "Alasan."), NOW)
            .unwrap();
        assert_eq!(case.review_on, None, "{name}");
        assert_eq!(event.review_on, None, "{name}");
    }
}

#[test]
fn an_action_based_on_another_revision_is_refused() {
    let mut case = History::reaching(Status::InReview).case;
    for revision in [0, case.revision - 1, case.revision + 1] {
        let error = refused(&mut case, &reviewer(), revision, approve("2027-03-27"));
        assert!(matches!(error, DomainError::Conflict(_)), "{revision}");
    }
}

#[test]
fn the_review_date_must_be_a_real_date_from_today_onwards() {
    let mut case = History::reaching(Status::InReview).case;
    let revision = case.revision;
    for date in ["2026-12-26", "2027-02-30", "27-12-2027", "2027-3-1", ""] {
        let error = refused(&mut case, &reviewer(), revision, approve(date));
        assert!(matches!(error, DomainError::Invalid(_)), "{date:?}");
    }
    case.apply(&reviewer(), revision, approve("2026-12-27"), NOW)
        .unwrap();
    assert_eq!(case.review_on.as_deref(), Some("2026-12-27"));
}

#[test]
fn decisions_need_a_reason() {
    for (name, status, user) in [
        ("withdraw_evidence", Status::Draft, owner()),
        ("request_changes", Status::InReview, reviewer()),
        ("approve", Status::InReview, reviewer()),
        ("reject", Status::InReview, reviewer()),
        ("reopen", Status::Approved, reviewer()),
        ("retire", Status::Approved, reviewer()),
    ] {
        let mut case = History::reaching(status).case;
        let revision = case.revision;
        for note in ["", " \n\t ", &"é".repeat(1001)] {
            let error = refused(&mut case, &user, revision, action(name, note));
            assert!(matches!(error, DomainError::Invalid(_)), "{name}");
        }
        // The limit counts characters, not bytes, and ignores surrounding whitespace.
        let longest = "é".repeat(1000);
        let event = case
            .apply(
                &user,
                revision,
                action(name, &format!("  {longest}\n")),
                NOW,
            )
            .unwrap();
        assert_eq!(event.note, Some(longest), "{name}");
    }
}

#[test]
fn request_fields_are_required_trimmed_and_limited() {
    type Field = fn(&mut RequestFields) -> &mut String;
    let limits: [(&str, Field, usize); 4] = [
        ("title", |f| &mut f.title, 100),
        ("department", |f| &mut f.department, 70),
        ("system", |f| &mut f.system, 100),
        ("purpose", |f| &mut f.purpose, 1600),
    ];
    for (name, field, limit) in limits {
        for value in [String::new(), "  ".into(), "é".repeat(limit + 1)] {
            let mut request = high_risk();
            *field(&mut request) = value;
            assert_invalid(Case::create(1, &owner(), request.clone(), NOW), name);

            let mut case = History::reaching(Status::Draft).case;
            let revision = case.revision;
            let edit = Action::Edit { fields: request };
            let error = refused(&mut case, &owner(), revision, edit);
            assert!(matches!(error, DomainError::Invalid(_)), "{name}");
        }
        let longest = "é".repeat(limit);
        let mut request = high_risk();
        *field(&mut request) = format!(" {longest} ");
        let (mut case, _) = Case::create(1, &owner(), request, NOW).unwrap();
        assert_eq!(*field(&mut case.fields), longest, "{name}");
    }
}

#[test]
fn evidence_is_validated_and_limited_to_thirty_items() {
    let item = |label: String, reference: String| Action::AddEvidence {
        control: Control::Evaluation,
        label,
        reference,
    };
    let mut case = History::new(high_risk()).case;
    let valid = || "DOK-1".to_owned();
    for invalid in [
        item(" ".into(), valid()),
        item("é".repeat(101), valid()),
        item(valid(), " ".into()),
        item(valid(), "é".repeat(301)),
    ] {
        let error = refused(&mut case, &owner(), 1, invalid);
        assert!(matches!(error, DomainError::Invalid(_)));
    }
    for _ in 0..30 {
        let longest = item("é".repeat(100), "é".repeat(300));
        case.apply(&owner(), case.revision, longest, NOW).unwrap();
    }
    let revision = case.revision;
    let error = refused(&mut case, &owner(), revision, item(valid(), valid()));
    assert!(matches!(error, DomainError::Invalid(_)));
}

#[test]
fn withdrawing_evidence_removes_and_records_the_chosen_item() {
    let mut case = History::reaching(Status::Draft).case;
    let revision = case.revision;
    let withdraw = |index| Action::WithdrawEvidence {
        index,
        note: "Dokumen usang.".into(),
    };
    let error = refused(&mut case, &owner(), revision, withdraw(3));
    assert!(matches!(error, DomainError::Invalid(_)));

    let event = case.apply(&owner(), revision, withdraw(1), NOW).unwrap();
    assert_eq!(event.evidence_index, Some(1));
    assert_eq!(event.evidence.unwrap().control, Control::HumanOversight);
    assert_eq!(case.missing_controls(), [Control::HumanOversight]);
}
