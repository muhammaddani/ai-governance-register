use ai_governance_register::model::{
    Action, Actor, Area, AuditEvent, Automation, Case, Control, DataClass, Impact, Influence,
    RequestFields, Role, Status,
};
use time::{Duration, OffsetDateTime, macros::datetime};

pub const NOW: OffsetDateTime = datetime!(2026-12-27 09:00 UTC);
pub const CONTROLS: [Control; 3] = [
    Control::DataProtection,
    Control::HumanOversight,
    Control::Evaluation,
];
pub const STATUSES: [Status; 6] = [
    Status::Draft,
    Status::InReview,
    Status::ChangesRequested,
    Status::Approved,
    Status::Rejected,
    Status::Retired,
];

pub fn actor(username: &str, role: Role) -> Actor {
    Actor {
        username: username.into(),
        name: format!("Nama {username}"),
        role,
    }
}

pub fn owner() -> Actor {
    actor("pengaju", Role::Requester)
}

pub fn reviewer() -> Actor {
    actor("peninjau", Role::Reviewer)
}

pub fn fields(data_class: DataClass, automation: Automation) -> RequestFields {
    RequestFields {
        title: "Ringkasan dokumen".into(),
        department: "Operasi".into(),
        system: "Asisten internal".into(),
        purpose: "Merangkum dokumen untuk diperiksa staf.".into(),
        data_class,
        automation,
        impact: Some(Impact {
            area: Area::General,
            influence: Influence::None,
            vulnerable_groups: false,
        }),
    }
}

pub fn high_risk() -> RequestFields {
    fields(DataClass::Restricted, Automation::ExternalAction)
}

pub fn add(control: Control) -> Action {
    Action::AddEvidence {
        control,
        label: "Bukti".into(),
        reference: "DOK-1".into(),
    }
}

pub fn approve(review_on: &str) -> Action {
    Action::Approve {
        note: "Kontrol sudah ditinjau.".into(),
        review_on: review_on.into(),
    }
}

/// A case together with the audit events that produced it, one minute apart.
pub struct History {
    pub case: Case,
    pub audit: Vec<AuditEvent>,
}

impl History {
    pub fn new(fields: RequestFields) -> Self {
        let (case, event) = Case::create(7, &owner(), fields, NOW).unwrap();
        Self {
            case,
            audit: vec![event],
        }
    }

    pub fn act(mut self, actor: &Actor, action: Action) -> Self {
        let at = NOW + Duration::minutes(self.case.revision as i64);
        let event = self
            .case
            .apply(actor, self.case.revision, action, at)
            .unwrap();
        self.audit.push(event);
        self
    }

    /// A high-risk case with evidence for every control, brought to `status` by real actions.
    pub fn reaching(status: Status) -> Self {
        let draft = CONTROLS
            .into_iter()
            .fold(Self::new(high_risk()), |history, control| {
                history.act(&owner(), add(control))
            });
        if status == Status::Draft {
            return draft;
        }
        let in_review = draft.act(&owner(), Action::Submit);
        let note = || "Alasan keputusan.".to_owned();
        match status {
            Status::Draft | Status::InReview => in_review,
            Status::ChangesRequested => {
                in_review.act(&reviewer(), Action::RequestChanges { note: note() })
            }
            Status::Rejected => in_review.act(&reviewer(), Action::Reject { note: note() }),
            Status::Approved => in_review.act(&reviewer(), approve("2027-03-27")),
            Status::Retired => in_review
                .act(&reviewer(), approve("2027-03-27"))
                .act(&reviewer(), Action::Retire { note: note() }),
        }
    }
}
