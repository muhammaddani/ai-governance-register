use std::{error::Error, fmt};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use time::{
    Date, OffsetDateTime, format_description::well_known::Rfc3339, macros::format_description,
};

#[derive(Debug)]
pub enum DomainError {
    Invalid(&'static str),
    Forbidden,
    NotFound,
    Conflict(&'static str),
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Invalid(message) | Self::Conflict(message) => message,
            Self::Forbidden => "Peran ini tidak dapat melakukan tindakan tersebut.",
            Self::NotFound => "Pengajuan tidak ditemukan.",
        };
        formatter.write_str(message)
    }
}

impl Error for DomainError {}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Requester,
    Reviewer,
    Auditor,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Actor {
    pub username: String,
    pub name: String,
    pub role: Role,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Draft,
    InReview,
    ChangesRequested,
    Approved,
    Rejected,
    Retired,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DataClass {
    Public,
    Internal,
    Restricted,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Automation {
    Advice,
    ExternalAction,
}

/// Where the AI is used. Every area but `General` is sensitive, after Annex III of the EU AI Act.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    General,
    Employment,
    Education,
    CreditAndInsurance,
    HealthAndPublicServices,
    Biometrics,
    CriticalInfrastructure,
    JusticeAndDemocracy,
}

/// How far the output counts in decisions about a person.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Influence {
    None,
    Influences,
    Decides,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub area: Area,
    pub influence: Influence,
    pub vulnerable_groups: bool,
}

impl Impact {
    fn risk(&self) -> Risk {
        let sensitive = self.area != Area::General;
        let judges_people = self.influence != Influence::None;
        if self.area == Area::CriticalInfrastructure
            || judges_people && (sensitive || self.vulnerable_groups)
        {
            Risk::High
        } else if judges_people || sensitive || self.vulnerable_groups {
            Risk::Medium
        } else {
            Risk::Low
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    Low,
    Medium,
    High,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Control {
    DataProtection,
    HumanOversight,
    Evaluation,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RequestFields {
    pub title: String,
    pub department: String,
    pub system: String,
    pub purpose: String,
    pub data_class: DataClass,
    pub automation: Automation,
    /// Missing in cases recorded before the impact questions existed. These keep their old risk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impact: Option<Impact>,
}

impl RequestFields {
    fn validate(&mut self) -> Result<()> {
        clean(
            &mut self.title,
            100,
            "Nama pengajuan harus diisi, maksimal 100 karakter.",
        )?;
        clean(
            &mut self.department,
            70,
            "Nama unit harus diisi, maksimal 70 karakter.",
        )?;
        clean(
            &mut self.system,
            100,
            "Nama alat AI harus diisi, maksimal 100 karakter.",
        )?;
        clean(
            &mut self.purpose,
            1600,
            "Tujuan penggunaan harus diisi, maksimal 1.600 karakter.",
        )?;
        Ok(())
    }

    fn require_impact(&self) -> Result<()> {
        if self.impact.is_none() {
            return Err(DomainError::Invalid(
                "Isi bidang penggunaan, pengaruh pada orang, dan kelompok rentan.",
            )
            .into());
        }
        Ok(())
    }

    pub fn risk(&self) -> Risk {
        let risk = match (self.data_class, self.automation) {
            (DataClass::Restricted, _) | (_, Automation::ExternalAction) => Risk::High,
            (DataClass::Internal, _) => Risk::Medium,
            (DataClass::Public, _) => Risk::Low,
        };
        // The impact can only raise the risk.
        self.impact
            .as_ref()
            .map_or(risk, |impact| risk.max(impact.risk()))
    }

    pub fn required_controls(&self) -> Vec<Control> {
        match self.risk() {
            Risk::Low => Vec::new(),
            Risk::Medium => vec![Control::DataProtection],
            Risk::High => vec![
                Control::DataProtection,
                Control::HumanOversight,
                Control::Evaluation,
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Evidence {
    pub control: Control,
    pub label: String,
    pub reference: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Case {
    pub id: u64,
    pub revision: u64,
    pub owner: Actor,
    pub status: Status,
    pub fields: RequestFields,
    pub evidence: Vec<Evidence>,
    pub review_on: Option<String>,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Edit {
        fields: RequestFields,
    },
    AddEvidence {
        control: Control,
        label: String,
        reference: String,
    },
    WithdrawEvidence {
        index: usize,
        note: String,
    },
    Submit,
    RequestChanges {
        note: String,
    },
    Approve {
        note: String,
        review_on: String,
    },
    Reject {
        note: String,
    },
    Reopen {
        note: String,
    },
    Retire {
        note: String,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AuditEvent {
    pub revision: u64,
    pub at: String,
    pub actor: Actor,
    pub action: String,
    pub previous_status: Option<Status>,
    pub status: Status,
    pub note: Option<String>,
    pub fields: Option<RequestFields>,
    pub evidence: Option<Evidence>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_index: Option<usize>,
    pub review_on: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Permissions {
    pub edit: bool,
    pub submit: bool,
    pub decide: bool,
    pub reopen: bool,
    pub retire: bool,
}

/// Whether an action is taken now or replayed from a history that may predate the impact questions.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum Mode {
    Live,
    Replay,
}

impl Case {
    pub fn create(
        id: u64,
        owner: &Actor,
        fields: RequestFields,
        now: OffsetDateTime,
    ) -> Result<(Self, AuditEvent)> {
        Self::start(id, owner, fields, now, Mode::Live)
    }

    pub(crate) fn start(
        id: u64,
        owner: &Actor,
        mut fields: RequestFields,
        now: OffsetDateTime,
        mode: Mode,
    ) -> Result<(Self, AuditEvent)> {
        if owner.role != Role::Requester {
            return Err(DomainError::Forbidden.into());
        }
        fields.validate()?;
        if mode == Mode::Live {
            fields.require_impact()?;
        }
        let case = Self {
            id,
            revision: 1,
            owner: owner.clone(),
            status: Status::Draft,
            fields,
            evidence: Vec::new(),
            review_on: None,
            updated_at: timestamp(now),
        };
        let mut event = case.event(owner, "created", None, None);
        event.fields = Some(case.fields.clone());
        Ok((case, event))
    }

    pub fn visible_to(&self, actor: &Actor) -> bool {
        actor.role != Role::Requester || self.owner.username == actor.username
    }

    pub fn permissions(&self, actor: &Actor) -> Permissions {
        let can_edit = actor.role == Role::Requester
            && self.owner.username == actor.username
            && matches!(self.status, Status::Draft | Status::ChangesRequested);
        // Nobody decides on their own request, whatever their role is now.
        let can_review = actor.role == Role::Reviewer && self.owner.username != actor.username;
        let approved_reviewer = can_review && self.status == Status::Approved;
        Permissions {
            edit: can_edit,
            submit: can_edit,
            decide: can_review && self.status == Status::InReview,
            reopen: approved_reviewer,
            retire: approved_reviewer,
        }
    }

    pub fn missing_controls(&self) -> Vec<Control> {
        self.fields
            .required_controls()
            .into_iter()
            .filter(|control| !self.evidence.iter().any(|item| item.control == *control))
            .collect()
    }

    pub fn apply(
        &mut self,
        actor: &Actor,
        revision: u64,
        action: Action,
        now: OffsetDateTime,
    ) -> Result<AuditEvent> {
        self.transition(actor, revision, action, now, Mode::Live)
    }

    pub(crate) fn transition(
        &mut self,
        actor: &Actor,
        revision: u64,
        action: Action,
        now: OffsetDateTime,
        mode: Mode,
    ) -> Result<AuditEvent> {
        if !self.visible_to(actor) {
            return Err(DomainError::NotFound.into());
        }
        if revision != self.revision {
            return Err(DomainError::Conflict(
                "Pengajuan sudah berubah. Muat ulang sebelum melanjutkan.",
            )
            .into());
        }
        // If the clock was set back, reuse the last recorded time to keep the history in order.
        let now = OffsetDateTime::parse(&self.updated_at, &Rfc3339)?.max(now);
        let permissions = self.permissions(actor);
        let previous = self.status;
        let mut fields = None;
        let mut evidence = None;
        let mut evidence_index = None;

        let (action_name, note) = match action {
            Action::Edit {
                fields: mut proposed,
            } if permissions.edit => {
                proposed.validate()?;
                if mode == Mode::Live || self.fields.impact.is_some() {
                    proposed.require_impact()?;
                }
                let mut note = None;
                let changed_context = self.fields.data_class != proposed.data_class
                    || self.fields.automation != proposed.automation
                    || self.fields.system != proposed.system
                    || self.fields.purpose != proposed.purpose
                    // Answering the questions for the first time does not change the use itself.
                    || self.fields.impact.is_some() && self.fields.impact != proposed.impact;
                if changed_context && !self.evidence.is_empty() {
                    self.evidence.clear();
                    note = Some("Bukti sebelumnya perlu diajukan kembali karena konteks penggunaan berubah.".into());
                }
                fields = Some(proposed.clone());
                self.fields = proposed;
                ("updated", note)
            }
            Action::AddEvidence {
                control,
                mut label,
                mut reference,
            } if permissions.edit => {
                if self.evidence.len() >= 30 {
                    return Err(DomainError::Invalid("Maksimal 30 bukti per pengajuan.").into());
                }
                clean(
                    &mut label,
                    100,
                    "Nama bukti harus diisi, maksimal 100 karakter.",
                )?;
                clean(
                    &mut reference,
                    300,
                    "Referensi bukti harus diisi, maksimal 300 karakter.",
                )?;
                let item = Evidence {
                    control,
                    label,
                    reference,
                };
                self.evidence.push(item.clone());
                evidence = Some(item);
                ("evidence_added", None)
            }
            Action::WithdrawEvidence { index, note } if permissions.edit => {
                let note = decision_note(note)?;
                if index >= self.evidence.len() {
                    return Err(
                        DomainError::Invalid("Bukti yang akan ditarik tidak ditemukan.").into(),
                    );
                }
                evidence = Some(self.evidence.remove(index));
                evidence_index = Some(index);
                ("evidence_withdrawn", Some(note))
            }
            Action::Submit if permissions.submit => {
                if mode == Mode::Live {
                    self.fields.require_impact()?;
                }
                self.status = Status::InReview;
                ("submitted", None)
            }
            Action::RequestChanges { note } if permissions.decide => {
                let note = decision_note(note)?;
                self.status = Status::ChangesRequested;
                ("changes_requested", Some(note))
            }
            Action::Approve { note, review_on } if permissions.decide => {
                let note = decision_note(note)?;
                if !self.missing_controls().is_empty() {
                    return Err(DomainError::Invalid(
                        "Lengkapi bukti kontrol yang wajib sebelum menyetujui.",
                    )
                    .into());
                }
                let date = Date::parse(&review_on, format_description!("[year]-[month]-[day]"))
                    .map_err(|_| {
                        DomainError::Invalid("Tanggal tinjau ulang harus berformat YYYY-MM-DD.")
                    })?;
                if date < now.date() {
                    return Err(
                        DomainError::Invalid("Tanggal tinjau ulang tidak boleh lewat.").into(),
                    );
                }
                self.review_on = Some(date.to_string());
                self.status = Status::Approved;
                ("approved", Some(note))
            }
            Action::Reject { note } if permissions.decide => {
                let note = decision_note(note)?;
                self.status = Status::Rejected;
                self.review_on = None;
                ("rejected", Some(note))
            }
            Action::Reopen { note } if permissions.reopen => {
                let note = decision_note(note)?;
                self.status = Status::InReview;
                self.review_on = None;
                ("reopened", Some(note))
            }
            Action::Retire { note } if permissions.retire => {
                let note = decision_note(note)?;
                self.status = Status::Retired;
                self.review_on = None;
                ("retired", Some(note))
            }
            _ => return Err(DomainError::Forbidden.into()),
        };

        self.revision += 1;
        self.updated_at = timestamp(now);
        let mut event = self.event(actor, action_name, Some(previous), note);
        event.fields = fields;
        event.evidence = evidence;
        event.evidence_index = evidence_index;
        Ok(event)
    }

    fn event(
        &self,
        actor: &Actor,
        action: &str,
        previous_status: Option<Status>,
        note: Option<String>,
    ) -> AuditEvent {
        AuditEvent {
            revision: self.revision,
            at: self.updated_at.clone(),
            actor: actor.clone(),
            action: action.to_owned(),
            previous_status,
            status: self.status,
            note,
            fields: None,
            evidence: None,
            evidence_index: None,
            review_on: self.review_on.clone(),
        }
    }
}

fn decision_note(mut note: String) -> Result<String> {
    clean(
        &mut note,
        1000,
        "Alasan keputusan harus diisi, maksimal 1.000 karakter.",
    )?;
    Ok(note)
}

fn clean(value: &mut String, limit: usize, message: &'static str) -> Result<()> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > limit {
        return Err(DomainError::Invalid(message).into());
    }
    *value = trimmed.to_owned();
    Ok(())
}

fn timestamp(now: OffsetDateTime) -> String {
    now.format(&Rfc3339).expect("valid UTC timestamp")
}

#[derive(Serialize)]
pub struct CaseView {
    #[serde(flatten)]
    case: Case,
    risk: Risk,
    required_controls: Vec<Control>,
    missing_controls: Vec<Control>,
    permissions: Permissions,
}

impl CaseView {
    pub fn new(case: Case, user: &Actor) -> Self {
        Self {
            risk: case.fields.risk(),
            required_controls: case.fields.required_controls(),
            missing_controls: case.missing_controls(),
            permissions: case.permissions(user),
            case,
        }
    }
}

#[derive(Serialize)]
pub struct RegisterView {
    pub today: String,
    pub cases: Vec<CaseView>,
}

#[derive(Serialize)]
pub struct DetailView {
    pub case: CaseView,
    pub audit: Vec<AuditEvent>,
}

#[derive(Deserialize, Serialize)]
pub struct AuditBundle {
    pub schema_version: u32,
    pub risk: Risk,
    pub case: Case,
    pub audit: Vec<AuditEvent>,
}

impl AuditBundle {
    pub fn new(case: Case, audit: Vec<AuditEvent>) -> Self {
        Self {
            schema_version: 2,
            risk: case.fields.risk(),
            case,
            audit,
        }
    }
}
