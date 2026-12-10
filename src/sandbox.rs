use std::sync::Mutex;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    audit,
    fixtures::{self, Fixture},
    model::{
        Action, Actor, AuditBundle, Case, CaseView, DetailView, DomainError, RegisterView,
        RequestFields,
    },
};

const MAX_INPUT: usize = 8 * 1024 * 1024;
static BRIDGE: Mutex<Bridge> = Mutex::new(Bridge {
    buffer: Vec::new(),
    sandbox: None,
});

struct Bridge {
    buffer: Vec<u8>,
    sandbox: Option<Sandbox>,
}

// The caller writes bytes to WebAssembly memory between commands. Rust owns both buffers.
#[unsafe(no_mangle)]
pub extern "C" fn prepare(length: usize) -> *mut u8 {
    let mut bridge = BRIDGE.lock().expect("single-threaded bridge");
    if length > MAX_INPUT {
        return std::ptr::null_mut();
    }
    bridge.buffer.resize(length, 0);
    bridge.buffer.as_mut_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn dispatch() -> usize {
    let mut bridge = BRIDGE.lock().expect("single-threaded bridge");
    let reply = match serde_json::from_slice::<Call>(&bridge.buffer) {
        Ok(call) => match call.execute(&mut bridge.sandbox) {
            Ok(reply) => reply,
            Err(error) => match error.downcast_ref::<DomainError>() {
                Some(reason) => json!({"status": match reason {
                    DomainError::Invalid(_) => 400,
                    DomainError::Forbidden => 403,
                    DomainError::NotFound => 404,
                    DomainError::Conflict(_) => 409,
                }, "error": reason.to_string()}),
                None => json!({"status": 500, "error": "Demo belum dapat memproses permintaan."}),
            },
        },
        Err(_) => json!({"status": 400, "error": "Format permintaan demo tidak valid."}),
    };
    bridge.buffer = serde_json::to_vec(&reply).expect("serializable reply");
    bridge.buffer.len()
}

#[unsafe(no_mangle)]
pub extern "C" fn response_ptr() -> *const u8 {
    BRIDGE
        .lock()
        .expect("single-threaded bridge")
        .buffer
        .as_ptr()
}

#[derive(Deserialize, Serialize)]
struct Sandbox {
    records: Vec<Fixture>,
    actor: Option<Actor>,
}

#[derive(Deserialize)]
struct Call {
    now: String,
    #[serde(flatten)]
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case")]
enum Operation {
    Start {
        snapshot: Option<Sandbox>,
    },
    Reset,
    Session,
    Select {
        username: String,
    },
    Logout,
    Cases,
    Case {
        id: u64,
    },
    Create {
        fields: RequestFields,
    },
    Apply {
        id: u64,
        revision: u64,
        command: Action,
    },
    Export {
        id: u64,
    },
    VerifyAudit {
        bundle: Box<AuditBundle>,
    },
    VerifyStoredAudit {
        id: u64,
    },
}

impl Call {
    fn execute(self, current: &mut Option<Sandbox>) -> Result<Value> {
        let now = OffsetDateTime::parse(&self.now, &Rfc3339)?;
        match self.operation {
            Operation::Start { snapshot } => {
                *current = Some(match snapshot {
                    Some(snapshot) => snapshot,
                    None => Sandbox {
                        records: fixtures::seeded(now)?,
                        actor: None,
                    },
                });
                Ok(json!({"data": null, "snapshot": current}))
            }
            Operation::Reset => {
                *current = Some(Sandbox {
                    records: fixtures::seeded(now)?,
                    actor: None,
                });
                Ok(json!({"data": null, "snapshot": current}))
            }
            command => current
                .as_mut()
                .ok_or(DomainError::NotFound)?
                .run(command, now),
        }
    }
}

impl Sandbox {
    fn run(&mut self, operation: Operation, now: OffsetDateTime) -> Result<Value> {
        match operation {
            Operation::Session => return Ok(json!({"data": self.actor})),
            Operation::Select { username } => {
                let actor = fixtures::actors()
                    .into_iter()
                    .find(|actor| actor.username == username)
                    .ok_or(DomainError::Forbidden)?;
                self.actor = Some(actor);
                return Ok(json!({"data": self.actor, "snapshot": self}));
            }
            Operation::Logout => {
                self.actor = None;
                return Ok(json!({"data": null, "snapshot": self}));
            }
            _ => {}
        }
        let Some(actor) = self.actor.as_ref() else {
            return Ok(json!({"status": 401, "error": "Pilih peran demo untuk membuka register."}));
        };
        let data = match operation {
            Operation::Cases => json!(RegisterView {
                today: now.date().to_string(),
                cases: self
                    .records
                    .iter()
                    .rev()
                    .filter(|entry| entry.case.visible_to(actor))
                    .map(|entry| CaseView::new(entry.case.clone(), actor))
                    .collect(),
            }),
            Operation::Case { id } => {
                let entry = self
                    .records
                    .iter()
                    .find(|entry| entry.case.id == id && entry.case.visible_to(actor))
                    .ok_or(DomainError::NotFound)?;
                json!(DetailView {
                    case: CaseView::new(entry.case.clone(), actor),
                    audit: entry.audit.clone()
                })
            }
            Operation::Export { id } => {
                let entry = self
                    .records
                    .iter()
                    .find(|entry| entry.case.id == id && entry.case.visible_to(actor))
                    .ok_or(DomainError::NotFound)?;
                json!(AuditBundle::new(entry.case.clone(), entry.audit.clone()))
            }
            Operation::VerifyAudit { bundle } => {
                if actor.role != crate::model::Role::Auditor {
                    return Err(DomainError::Forbidden.into());
                }
                return Ok(verify_reply(&bundle));
            }
            Operation::VerifyStoredAudit { id } => {
                if actor.role != crate::model::Role::Auditor {
                    return Err(DomainError::Forbidden.into());
                }
                let entry = self
                    .records
                    .iter()
                    .find(|entry| entry.case.id == id)
                    .ok_or(DomainError::NotFound)?;
                return Ok(verify_reply(&AuditBundle::new(
                    entry.case.clone(),
                    entry.audit.clone(),
                )));
            }
            Operation::Create { fields } => {
                if self.records.len() >= 24 {
                    return Err(DomainError::Conflict(
                        "Demo mencapai batas 24 pengajuan. Atur ulang untuk mencoba lagi.",
                    )
                    .into());
                }
                let (case, event) =
                    Case::create(self.records.len() as u64 + 1, actor, fields, now)?;
                let view = CaseView::new(case.clone(), actor);
                self.records.push(Fixture {
                    case,
                    audit: vec![event],
                });
                return Ok(json!({"data": view, "snapshot": self}));
            }
            Operation::Apply {
                id,
                revision,
                command,
            } => {
                let entry = self
                    .records
                    .iter_mut()
                    .find(|entry| entry.case.id == id && entry.case.visible_to(actor))
                    .ok_or(DomainError::NotFound)?;
                if entry.audit.len() >= 80 {
                    return Err(
                        DomainError::Conflict("Pengajuan demo mencapai batas 80 revisi.").into(),
                    );
                }
                let event = entry.case.apply(actor, revision, command, now)?;
                entry.audit.push(event);
                let view = CaseView::new(entry.case.clone(), actor);
                return Ok(json!({"data": view, "snapshot": self}));
            }
            _ => unreachable!("session operations handled before role checks"),
        };
        Ok(json!({"data": data}))
    }
}

fn verify_reply(bundle: &AuditBundle) -> Value {
    match audit::verify(bundle) {
        Ok(report) => json!({"data": report}),
        Err(error) => json!({"status": 422, "error": format!("{error:#}")}),
    }
}
