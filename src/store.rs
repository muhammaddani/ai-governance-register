use std::{fs, path::Path};

use anyhow::{Result, ensure};
use redb::{
    Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    WriteTransaction,
};

use crate::{
    auth::User,
    model::{
        Action, Actor, AuditEvent, Automation, Case, Control, DataClass, DomainError,
        RequestFields, Role,
    },
};

const USERS: TableDefinition<&str, &[u8]> = TableDefinition::new("users");
const CASES: TableDefinition<u64, &[u8]> = TableDefinition::new("cases");
const EVENTS: TableDefinition<(u64, u64), &[u8]> = TableDefinition::new("events");
const META: TableDefinition<&str, u64> = TableDefinition::new("metadata");
const CASE_ID: &str = "next_case_id";

pub struct Store {
    database: Database,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let database = Database::create(path)?;
        let tx = database.begin_write()?;
        tx.open_table(USERS)?;
        tx.open_table(CASES)?;
        tx.open_table(EVENTS)?;
        tx.open_table(META)?;
        tx.commit()?;
        Ok(Self { database })
    }

    pub fn add_user(&self, user: &User) -> Result<()> {
        let tx = self.database.begin_write()?;
        {
            let mut table = tx.open_table(USERS)?;
            ensure!(
                table.get(user.actor.username.as_str())?.is_none(),
                "Nama pengguna sudah terdaftar."
            );
            let encoded = serde_json::to_vec(user)?;
            table.insert(user.actor.username.as_str(), encoded.as_slice())?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn user(&self, username: &str) -> Result<Option<User>> {
        let tx = self.database.begin_read()?;
        let table = tx.open_table(USERS)?;
        let Some(value) = table.get(username)? else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_slice(value.value())?))
    }

    pub fn cases(&self, actor: &Actor) -> Result<Vec<Case>> {
        let tx = self.database.begin_read()?;
        let table = tx.open_table(CASES)?;
        let mut cases = Vec::new();
        for entry in table.iter()?.rev() {
            let (_, value) = entry?;
            let case: Case = serde_json::from_slice(value.value())?;
            if case.visible_to(actor) {
                cases.push(case);
            }
        }
        Ok(cases)
    }

    pub fn detail(&self, id: u64, actor: &Actor) -> Result<(Case, Vec<AuditEvent>)> {
        let tx = self.database.begin_read()?;
        let cases = tx.open_table(CASES)?;
        let value = cases.get(id)?.ok_or(DomainError::NotFound)?;
        let case: Case = serde_json::from_slice(value.value())?;
        if !case.visible_to(actor) {
            return Err(DomainError::NotFound.into());
        }
        let events = tx.open_table(EVENTS)?;
        let mut history = Vec::new();
        for event in events.range((id, 0)..=(id, u64::MAX))? {
            let (_, event) = event?;
            history.push(serde_json::from_slice(event.value())?);
        }
        Ok((case, history))
    }

    pub fn create_case(&self, actor: &Actor, fields: RequestFields) -> Result<Case> {
        let tx = self.database.begin_write()?;
        let id = next_id(&tx)?;
        let (case, event) = Case::create(id, actor, fields)?;
        save_case(&tx, &case, &event)?;
        tx.commit()?;
        Ok(case)
    }

    pub fn apply(&self, actor: &Actor, id: u64, revision: u64, action: Action) -> Result<Case> {
        let tx = self.database.begin_write()?;
        let mut case = {
            let table = tx.open_table(CASES)?;
            let value = table.get(id)?.ok_or(DomainError::NotFound)?;
            serde_json::from_slice::<Case>(value.value())?
        };
        let event = case.apply(actor, revision, action)?;
        save_case(&tx, &case, &event)?;
        tx.commit()?;
        Ok(case)
    }

    pub fn seed_demo(&self) -> Result<()> {
        let tx = self.database.begin_write()?;
        {
            let mut users = tx.open_table(USERS)?;
            if !users.is_empty()? {
                return Ok(());
            }
            for (username, name, role, password) in [
                (
                    "pengaju",
                    "Nadia Putri",
                    Role::Requester,
                    "demo-pengaju-2026",
                ),
                (
                    "peninjau",
                    "Arif Wibowo",
                    Role::Reviewer,
                    "demo-peninjau-2026",
                ),
                ("auditor", "Rani Sari", Role::Auditor, "demo-auditor-2026"),
            ] {
                let user = User::new(username, name, role, password)?;
                let encoded = serde_json::to_vec(&user)?;
                users.insert(username, encoded.as_slice())?;
            }
        }
        let owner = Actor {
            username: "pengaju".into(),
            name: "Nadia Putri".into(),
            role: Role::Requester,
        };
        let reviewer = Actor {
            username: "peninjau".into(),
            name: "Arif Wibowo".into(),
            role: Role::Reviewer,
        };
        let due = (time::OffsetDateTime::now_utc().date() + time::Duration::days(30)).to_string();

        demo_case(
            &tx,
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
            &tx,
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
        demo_case(&tx, &owner, demo_fields(
            "Ringkasan laporan pemasok", "Pengadaan", "Peringkas dokumen",
            "Meringkas dokumen pemasok agar tim dapat membandingkan syarat layanan.",
            DataClass::Internal, Automation::Advice,
        ), vec![
            (&owner, Action::Submit),
            (&reviewer, Action::RequestChanges { note: "Cantumkan batas dokumen pemasok yang boleh diproses, beserta referensi pelindungan data.".into() }),
        ])?;
        demo_case(
            &tx,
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
        tx.commit()?;
        Ok(())
    }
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
    }
}

fn demo_case(
    tx: &WriteTransaction,
    owner: &Actor,
    fields: RequestFields,
    actions: Vec<(&Actor, Action)>,
) -> Result<()> {
    let (mut case, event) = Case::create(next_id(tx)?, owner, fields)?;
    save_case(tx, &case, &event)?;
    for (actor, action) in actions {
        let event = case.apply(actor, case.revision, action)?;
        save_case(tx, &case, &event)?;
    }
    Ok(())
}

fn next_id(tx: &WriteTransaction) -> Result<u64> {
    let mut meta = tx.open_table(META)?;
    let next = meta.get(CASE_ID)?.map_or(1, |value| value.value());
    meta.insert(
        CASE_ID,
        next.checked_add(1).ok_or(DomainError::Conflict(
            "Register mencapai batas nomor pengajuan.",
        ))?,
    )?;
    Ok(next)
}

fn save_case(tx: &WriteTransaction, case: &Case, event: &AuditEvent) -> Result<()> {
    let record = serde_json::to_vec(case)?;
    let event_record = serde_json::to_vec(event)?;
    tx.open_table(CASES)?.insert(case.id, record.as_slice())?;
    let event_key = (case.id, event.revision);
    ensure!(
        tx.open_table(EVENTS)?
            .insert(event_key, event_record.as_slice())?
            .is_none(),
        "Duplicate audit revision"
    );
    Ok(())
}
