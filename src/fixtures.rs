use anyhow::Result;
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

use crate::model::{
    Action, Actor, Area, AuditEvent, Automation, Case, Control, DataClass, Impact, Influence,
    RequestFields, Role,
};

#[derive(Deserialize, Serialize)]
pub struct Fixture {
    pub case: Case,
    pub audit: Vec<AuditEvent>,
}

pub fn actors() -> [Actor; 3] {
    [
        Actor {
            username: "pengaju".into(),
            name: "Nadia Putri".into(),
            role: Role::Requester,
        },
        Actor {
            username: "peninjau".into(),
            name: "Arif Wibowo".into(),
            role: Role::Reviewer,
        },
        Actor {
            username: "auditor".into(),
            name: "Rani Sari".into(),
            role: Role::Auditor,
        },
    ]
}

pub fn seeded(now: OffsetDateTime) -> Result<Vec<Fixture>> {
    let [owner, reviewer, _] = actors();
    let mut records = Vec::new();
    let due = (now.date() + Duration::days(30)).to_string();

    demo_case(
        &mut records,
        now,
        &owner,
        demo_fields(
            "Ringkasan kebijakan internal",
            "Sekretariat",
            "Asisten dokumen",
            "Meringkas dokumen kebijakan internal untuk membantu staf mencari jawaban. Staf memeriksa sumber sebelum memakai hasilnya.",
            DataClass::Internal,
            Automation::Advice,
        ),
        vec![
            (
                &owner,
                Action::AddEvidence {
                    control: Control::DataProtection,
                    label: "Daftar dokumen yang diizinkan".into(),
                    reference: "DEMO-DOC-014".into(),
                },
            ),
            (&owner, Action::Submit),
            (
                &reviewer,
                Action::Approve {
                    note: "Dokumen yang dipakai terbatas pada daftar yang ditinjau.".into(),
                    review_on: due,
                },
            ),
        ],
    )?;
    demo_case(
        &mut records,
        now,
        &owner,
        demo_fields(
            "Triase tiket pelanggan",
            "Layanan Pelanggan",
            "Asisten tiket",
            "Mengklasifikasi keluhan dan mengusulkan jawaban. Percobaan juga menguji pengiriman tanggapan otomatis pada antrean terpilih.",
            DataClass::Restricted,
            Automation::ExternalAction,
        ),
        vec![
            (
                &owner,
                Action::AddEvidence {
                    control: Control::DataProtection,
                    label: "Pemetaan aliran data pelanggan".into(),
                    reference: "DEMO-DATA-021".into(),
                },
            ),
            (&owner, Action::Submit),
        ],
    )?;
    demo_case(&mut records, now, &owner, demo_fields(
            "Ringkasan laporan pemasok", "Pengadaan", "Peringkas dokumen",
            "Meringkas dokumen pemasok agar tim dapat membandingkan syarat layanan.",
            DataClass::Internal, Automation::Advice,
        ), vec![
            (&owner, Action::Submit),
            (&reviewer, Action::RequestChanges { note: "Cantumkan batas dokumen pemasok yang boleh diproses, beserta referensi pelindungan data.".into() }),
        ])?;
    demo_case(
        &mut records,
        now,
        &owner,
        demo_fields(
            "Draf artikel pusat bantuan",
            "Komunikasi",
            "Asisten penulisan",
            "Menyusun draf dari sumber publik untuk diedit oleh staf komunikasi sebelum diterbitkan.",
            DataClass::Public,
            Automation::Advice,
        ),
        vec![],
    )?;
    Ok(records)
}

fn demo_fields(
    title: &str,
    department: &str,
    system: &str,
    purpose: &str,
    data_class: DataClass,
    automation: Automation,
) -> RequestFields {
    RequestFields {
        title: title.into(),
        department: department.into(),
        system: system.into(),
        purpose: purpose.into(),
        data_class,
        automation,
        impact: Some(Impact {
            area: Area::General,
            influence: Influence::None,
            vulnerable_groups: false,
        }),
    }
}

fn demo_case(
    records: &mut Vec<Fixture>,
    now: OffsetDateTime,
    owner: &Actor,
    fields: RequestFields,
    actions: Vec<(&Actor, Action)>,
) -> Result<()> {
    let (mut case, event) = Case::create(records.len() as u64 + 1, owner, fields, now)?;
    let mut audit = vec![event];
    for (actor, action) in actions {
        let event = case.apply(actor, case.revision, action, now)?;
        audit.push(event);
    }
    records.push(Fixture { case, audit });
    Ok(())
}
