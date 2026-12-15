//! Synthetic history shared by the local and staging demos. Use the same
//! participation, grading and report projections as live school transactions.
use crate::{InitialSchool, Sql, Store};
use edaya_school::domain::{academics::catalog::GradeScale, *};
use serde::Deserialize;

use edaya_school::domain::{
    assessments::{Create, Mark},
    documents::files::{Attachment, Photo},
    feedback::{Round, Template},
    finance::{
        Action, Allocation, Change, Enroll as FeeEnrollment, Record, Reduction, ReverseAllocation,
        ReversePayment, ServiceEdit,
    },
    onboarding::curriculum::ReportModule,
    reporting::results::Generate,
    school_life::{
        attendance::{self, Occurrence, Sheet, Submit},
        logbook::{ChapterLink, Matter},
    },
};
use edaya_school::{
    ports::{
        assessments::{Assessments, Grading},
        documents::Files,
        enrollment::Placements,
        feedback::Feedback,
        finance::Finance,
        reporting::Reports,
        school_life::{Attendance, Logbook},
    },
    services::{
        documents::files, enrollment::participation, finance as ledger, reporting::reports,
    },
};

impl<D: Sql> Sql for &D {
    fn execute(&self, sql: &str, args: &[&str]) -> Result<()> {
        (**self).execute(sql, args)
    }
    fn documents(&self, sql: &str, args: &[&str]) -> Result<Vec<String>> {
        (**self).documents(sql, args)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct History {
    calls: Vec<Submit>,
    daily: Vec<Submit>,
    progress: Vec<edaya_school::domain::school_life::logbook::Entry>,
    student_photos: Vec<Attachment>,
    cancellations: Vec<Reduction>,
    waivers: Vec<Reduction>,
    forms: Vec<Template>,
    campaigns: Vec<Round>,
    chapters: Vec<Matter>,
    services: Vec<ServiceEdit>,
    /// Optional QA starting state for retrying an interrupted billing run.
    #[serde(default)]
    failed_billing_services: Vec<String>,
    subscriptions: Vec<FeeEnrollment>,
    pub(super) payments: Vec<PaymentHistory>,
    scales: Vec<GradeScale>,
    modules: Vec<ReportModule>,
    pub(super) assessments: Vec<Create>,
    marks: Vec<Mark>,
    pub(super) reports: Vec<Publication>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct PaymentHistory {
    #[serde(flatten)]
    receipt: Record,
    reverse_caused_allocations: Option<Releases>,
    #[serde(default)]
    reverse_payment: bool,
    refund: Option<Record>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Releases {
    charge_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Publication {
    #[serde(flatten)]
    request: Generate,
    published_at: Option<Instant>,
    homeroom_comment: Option<String>,
}

impl History {
    pub fn load(&self, db: &impl Sql, seed: &InitialSchool) -> Result<()> {
        let store = Store::open(db, &seed.school.id)?;
        let owner = seed
            .school
            .owner_subject_id
            .as_ref()
            .ok_or(Error::Missing)?;
        for placement in &seed.enrollments {
            let class = store.class(&placement.class_group_id)?;
            if placement.academic_year_id != class.academic_year_id {
                return Err(Error::Forbidden);
            }
            participation::admit(&store, &class, placement, &[], placement.created_at)?;
        }
        for chapter in &self.chapters {
            store.store_chapter(chapter)?;
            for offering in seed
                .class_subjects
                .iter()
                .filter(|o| o.subject_id == chapter.subject_id)
            {
                let mut link = ChapterLink::mirror(&offering.id, &chapter.id, chapter.created_at);
                let events: Vec<_> = self
                    .progress
                    .iter()
                    .filter(|e| e.class_subject_matter_id == link.id)
                    .map(|e| (e.recorded_at, e.completed))
                    .collect();
                link.refresh(&events);
                store.store_linked_chapter(&link)?;
            }
        }
        for entry in &self.progress {
            store.store_progress(entry)?;
        }
        for form in &self.forms {
            store.save_form(form)?;
        }
        for campaign in &self.campaigns {
            store.save_round(campaign)?;
        }
        let principal = Principal {
            subject: owner.clone(),
            assurance: Assurance::Strong,
            teacher_scope: None,
        };
        let at = seed.school.created_at;
        let session = edaya_school::services::current_session(
            &store,
            &seed.school.id,
            &principal,
            Default::default(),
            at,
        )?;
        for file in &self.student_photos {
            store.accept_upload(session.actor.profile(), file, at)?;
            files::publish(
                &store,
                &session,
                Photo {
                    request_id: format!("publish-{}", file.id),
                    student_id: StudentId::new(&file.owner_id)?,
                    attachment_id: file.id.clone(),
                },
                file.size_bytes,
                at,
            )?;
        }
        let actor = session.actor;
        for call in &self.calls {
            let lesson = seed
                .lessons
                .iter()
                .find(|l| {
                    matches!(
                        &call.occurrence,
                        Occurrence::Lesson { lesson_session_id } if lesson_session_id == &l.id
                    )
                })
                .ok_or(Error::Missing)?;
            edaya_school::services::school_life::attendance::change(
                &store,
                &actor,
                attendance::Action::Submitted,
                call.clone(),
                lesson.ends_at,
            )?;
        }
        // Historical daily sheets can predate a switch to per-lesson calls.
        // Preserve incomplete drafts without changing the class's current mode.
        for call in &self.daily {
            let Occurrence::Daily {
                class_group_id,
                date,
            } = &call.occurrence
            else {
                return Err(Error::Invalid("Daily attendance expected"));
            };
            let day = date.and_time(chrono::NaiveTime::MIN).and_utc();
            let class = store.class(class_group_id)?;
            let roster = store.participants(class_group_id, day, None)?;
            let mut sheet = Sheet::fresh(&class, &call.occurrence, day, day)?;
            let action = if call.entries.len() == roster.len() {
                attendance::Action::Submitted
            } else {
                attendance::Action::DraftSaved
            };
            sheet.apply(action, call, actor.profile(), day, roster)?;
            store.save(actor.profile(), action, call, &sheet)?;
        }
        for service in &self.services {
            ledger::edit(&store, &actor, Action::Create, service.clone(), at)?;
        }
        for service_id in &self.failed_billing_services {
            let run = store
                .fee_runs(service_id)?
                .into_iter()
                .find(|run| run.status == "pending")
                .ok_or(Error::Invalid("Expected a pending demo billing run"))?;
            ledger::mark_failed(&store, &run.id, at)?;
        }
        for row in &self.subscriptions {
            ledger::enroll(&store, &actor, row.clone(), at)?;
        }
        for waiver in &self.waivers {
            ledger::reduce(&store, &actor, Change::Waive, waiver.clone(), at)?;
        }
        for cancel in &self.cancellations {
            ledger::reduce(&store, &actor, Change::Cancel, cancel.clone(), at)?;
        }
        for payment in &self.payments {
            let at = payment.receipt.payment_date;
            let receipt = ledger::record(&store, &actor, false, payment.receipt.clone(), at)?;
            if let Some(releases) = &payment.reverse_caused_allocations {
                let rows: Vec<Allocation> = store.query(
                    "SELECT doc FROM fee_allocations WHERE doc->>'$.causedByPaymentId'=?",
                    &[&receipt.id],
                )?;
                for row in rows
                    .into_iter()
                    .filter(|a| releases.charge_ids.contains(&a.charge_id))
                {
                    ledger::release(
                        &store,
                        &actor,
                        ReverseAllocation {
                            allocation_id: row.id,
                        },
                        at,
                    )?;
                }
            }
            if payment.reverse_payment {
                ledger::reverse(
                    &store,
                    &actor,
                    ReversePayment {
                        payment_id: receipt.id,
                        reverse_allocation_ids: vec![],
                    },
                    at,
                )?;
            }
            if let Some(refund) = &payment.refund {
                let mut request = refund.clone();
                request.account_id = Some(receipt.account_id);
                ledger::record(&store, &actor, true, request, refund.payment_date)?;
            }
        }
        for scale in &self.scales {
            store.store_scale(scale, false)?;
        }
        for module in &self.modules {
            store.save_module(module)?;
        }
        for input in &self.assessments {
            let mut sheet = input.clone().build(seed.school.created_at)?;
            let class = store.class(&sheet.class_group_id)?;
            let grade = seed
                .grades
                .iter()
                .find(|g| g.id == class.grade_level_id)
                .ok_or(Error::Missing)?;
            let mut marks: Vec<_> = self
                .marks
                .iter()
                .filter(|m| m.assessment_id == sheet.id)
                .cloned()
                .collect();
            let mut roster = vec![];
            for mark in &mut marks {
                mark.capture(&sheet, grade.policy(&class.academic_year_id))?;
                roster.push(mark.student_id.clone());
            }
            if !marks.is_empty() && marks.iter().all(Mark::complete) {
                sheet.submit(
                    owner,
                    roster.clone(),
                    &marks,
                    sheet.ends_at.unwrap_or(sheet.created_at),
                )?;
            }
            store.store_assessment(&sheet)?;
            for mark in marks {
                store.store_result(&mark)?;
            }
            store.project_grading(&sheet, &class.academic_year_id, &roster)?;
        }
        let mut cards = vec![];
        for item in &self.reports {
            let request = &item.request;
            let p = seed
                .periods
                .iter()
                .find(|p| p.id == request.period_id)
                .ok_or(Error::Missing)?;
            let class = edaya_school::services::reporting::results::group_at_end(
                &store,
                &request.student_id,
                p,
            )?;
            let mut report = reports::build(
                &store,
                request.clone(),
                &class,
                p,
                None,
                request.generated_at.unwrap_or(seed.school.created_at),
                false,
            )?;
            report.teacher_comment = item.homeroom_comment.clone();
            if let Some(at) = item.published_at {
                report = report.publish(at);
            }
            cards.push(report);
        }
        for class in &seed.classes {
            for period in &seed.periods {
                let mut cohort: Vec<_> = cards
                    .iter()
                    .filter(|r| r.class_group_id == class.id && r.period_id == period.id)
                    .cloned()
                    .collect();
                edaya_school::domain::reporting::results::rank_cohort(&mut cohort)?;
                for card in cohort {
                    store.store_report(&card)?;
                }
            }
        }
        Ok(())
    }
}
