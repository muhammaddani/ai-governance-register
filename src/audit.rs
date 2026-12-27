use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::model::{Action, AuditBundle, AuditEvent, Case, Mode, Risk, Status};

#[derive(Serialize)]
pub struct Verification {
    pub case_id: u64,
    pub revisions_checked: usize,
    pub final_status: Status,
    pub risk: Risk,
    /// False if the risk follows the older rules, which did not ask about the impact on people.
    pub impact_assessed: bool,
}

pub fn verify(bundle: &AuditBundle) -> Result<Verification> {
    ensure!(
        matches!(bundle.schema_version, 1 | 2),
        "Versi format audit tidak didukung."
    );
    ensure!(bundle.case.id != 0, "Nomor pengajuan tidak valid.");
    let (first, subsequent) = bundle
        .audit
        .split_first()
        .context("Riwayat audit kosong.")?;
    let fields = first
        .fields
        .clone()
        .context("Revisi 1 tidak memuat rincian pengajuan.")?;
    let (mut case, generated) = Case::start(
        bundle.case.id,
        &first.actor,
        fields,
        event_time(first)?,
        Mode::Replay,
    )
    .context("Revisi 1 tidak dapat diputar ulang")?;
    compare(first, &generated)?;

    for event in subsequent {
        ensure!(
            event_time(event)? >= OffsetDateTime::parse(&case.updated_at, &Rfc3339)?,
            "Waktu revisi {} lebih awal dari revisi sebelumnya.",
            event.revision
        );
        let action = replay_action(event).with_context(|| format!("Revisi {}", event.revision))?;
        let generated = case
            .transition(
                &event.actor,
                case.revision,
                action,
                event_time(event)?,
                Mode::Replay,
            )
            .with_context(|| format!("Revisi {} tidak dapat diputar ulang", event.revision))?;
        compare(event, &generated)?;
    }
    ensure!(
        case == bundle.case,
        "Rincian pengajuan akhir berbeda dari hasil pemutaran ulang."
    );
    let impact_assessed = case.fields.impact.is_some();
    ensure!(
        bundle.schema_version == 2 || !impact_assessed,
        "Versi format audit tidak sesuai dengan isinya."
    );
    let risk = case.fields.risk();
    ensure!(
        risk == bundle.risk,
        "Risiko di berkas berbeda dari hasil perhitungan aturan."
    );
    Ok(Verification {
        case_id: case.id,
        revisions_checked: bundle.audit.len(),
        final_status: case.status,
        risk,
        impact_assessed,
    })
}

fn compare(expected: &AuditEvent, actual: &AuditEvent) -> Result<()> {
    ensure!(
        expected == actual,
        "Revisi {} tidak cocok dengan transisi yang dihasilkan.",
        expected.revision
    );
    Ok(())
}

fn event_time(event: &AuditEvent) -> Result<OffsetDateTime> {
    OffsetDateTime::parse(&event.at, &Rfc3339)
        .with_context(|| format!("Waktu revisi {} tidak valid", event.revision))
}

fn replay_action(event: &AuditEvent) -> Result<Action> {
    let note = || event.note.clone().context("Alasan keputusan tidak ada.");
    Ok(match event.action.as_str() {
        "updated" => Action::Edit {
            fields: event.fields.clone().context("Rincian baru tidak ada.")?,
        },
        "evidence_added" => {
            let item = event.evidence.clone().context("Rincian bukti tidak ada.")?;
            Action::AddEvidence {
                control: item.control,
                label: item.label,
                reference: item.reference,
            }
        }
        "evidence_withdrawn" => Action::WithdrawEvidence {
            index: event
                .evidence_index
                .context("Nomor bukti yang ditarik tidak ada.")?,
            note: note()?,
        },
        "submitted" => Action::Submit,
        "changes_requested" => Action::RequestChanges { note: note()? },
        "approved" => Action::Approve {
            note: note()?,
            review_on: event
                .review_on
                .clone()
                .context("Tanggal tinjau ulang tidak ada.")?,
        },
        "rejected" => Action::Reject { note: note()? },
        "reopened" => Action::Reopen { note: note()? },
        "retired" => Action::Retire { note: note()? },
        _ => bail!("Jenis tindakan tidak dikenal."),
    })
}
