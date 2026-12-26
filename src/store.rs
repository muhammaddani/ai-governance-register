use std::{fs, path::Path};

use anyhow::{Result, ensure};
use redb::{
    Database, ReadableDatabase, ReadableTable, ReadableTableMetadata, TableDefinition,
    WriteTransaction,
};

use ai_governance_register::{
    fixtures,
    model::{Action, Actor, AuditEvent, Case, DomainError, RequestFields},
};
use time::OffsetDateTime;

use crate::auth::User;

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

    pub fn set_password(&self, username: &str, password: &str) -> Result<()> {
        let tx = self.database.begin_write()?;
        {
            let mut table = tx.open_table(USERS)?;
            let existing: User = {
                let value = table
                    .get(username)?
                    .ok_or_else(|| anyhow::anyhow!("Akun tidak ditemukan."))?;
                serde_json::from_slice(value.value())?
            };
            let actor = existing.actor;
            let replacement = User::new(&actor.username, &actor.name, actor.role, password)?;
            let encoded = serde_json::to_vec(&replacement)?;
            table.insert(username, encoded.as_slice())?;
        }
        tx.commit()?;
        Ok(())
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
        let (case, event) = Case::create(id, actor, fields, OffsetDateTime::now_utc())?;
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
        let event = case.apply(actor, revision, action, OffsetDateTime::now_utc())?;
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
            for actor in fixtures::actors() {
                let user = User::new(
                    &actor.username,
                    &actor.name,
                    actor.role,
                    &format!("demo-{}-2026", actor.username),
                )?;
                let encoded = serde_json::to_vec(&user)?;
                users.insert(actor.username.as_str(), encoded.as_slice())?;
            }
        }
        for entry in fixtures::seeded(OffsetDateTime::now_utc())? {
            ensure!(next_id(&tx)? == entry.case.id, "Unexpected demo case ID");
            for event in entry.audit {
                save_case(&tx, &entry.case, &event)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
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

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use ai_governance_register::{audit, model::AuditBundle};

    use super::*;

    struct TemporaryDatabase(PathBuf);

    impl TemporaryDatabase {
        fn new(name: &str) -> Self {
            let file = format!("register-ai-{}-{name}.redb", std::process::id());
            Self(std::env::temp_dir().join(file))
        }
    }

    impl Drop for TemporaryDatabase {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }

    #[test]
    fn stored_history_is_complete_and_survives_a_restart() {
        let file = TemporaryDatabase::new("restart");
        let [owner, _, auditor] = fixtures::actors();
        let store = Store::open(&file.0).unwrap();
        store.seed_demo().unwrap();
        let (draft, _) = store.detail(4, &owner).unwrap();
        let case = store
            .apply(&owner, 4, draft.revision, Action::Submit)
            .unwrap();
        drop(store);

        let store = Store::open(&file.0).unwrap();
        assert_eq!(store.detail(4, &auditor).unwrap().0, case);
        for id in 1..=4 {
            let (case, history) = store.detail(id, &auditor).unwrap();
            let revisions: Vec<_> = history.iter().map(|event| event.revision).collect();
            assert_eq!(revisions, (1..=case.revision).collect::<Vec<_>>());
            audit::verify(&AuditBundle::new(case, history)).unwrap();
        }
    }

    #[test]
    fn a_refused_action_leaves_no_trace() {
        let file = TemporaryDatabase::new("refused");
        let [owner, reviewer, auditor] = fixtures::actors();
        let store = Store::open(&file.0).unwrap();
        store.seed_demo().unwrap();
        // Demo case 2 is in review and still misses two controls.
        let before = store.detail(2, &auditor).unwrap();
        let approve = || Action::Approve {
            note: "Disetujui.".into(),
            review_on: "9999-12-31".into(),
        };
        let revision = before.0.revision;
        for (actor, revision) in [
            (&reviewer, revision),
            (&reviewer, revision - 1),
            (&owner, revision),
            (&auditor, revision),
        ] {
            assert!(store.apply(actor, 2, revision, approve()).is_err());
            assert_eq!(store.detail(2, &auditor).unwrap(), before);
        }
    }

    #[test]
    fn a_recorded_revision_is_never_overwritten() {
        let file = TemporaryDatabase::new("overwrite");
        let [_, _, auditor] = fixtures::actors();
        let store = Store::open(&file.0).unwrap();
        store.seed_demo().unwrap();
        let before = store.detail(1, &auditor).unwrap();
        let (mut case, mut event) = (before.0.clone(), before.1[0].clone());
        case.fields.title = "Judul lain".into();
        event.note = Some("Catatan lain".into());

        let tx = store.database.begin_write().unwrap();
        assert!(save_case(&tx, &case, &event).is_err());
        drop(tx);
        assert_eq!(store.detail(1, &auditor).unwrap(), before);
    }

    #[test]
    fn requesters_only_see_their_own_cases() {
        let file = TemporaryDatabase::new("visibility");
        let [owner, reviewer, _] = fixtures::actors();
        let mut stranger = owner.clone();
        stranger.username = "pengaju-lain".into();
        let store = Store::open(&file.0).unwrap();
        store.seed_demo().unwrap();
        let fields = store.detail(1, &owner).unwrap().0.fields;
        let own = store.create_case(&stranger, fields).unwrap();

        assert_eq!(store.cases(&stranger).unwrap(), [own]);
        assert!(store.detail(1, &stranger).is_err());
        assert_eq!(store.cases(&owner).unwrap().len(), 4);
        assert_eq!(store.cases(&reviewer).unwrap().len(), 5);
    }
}
