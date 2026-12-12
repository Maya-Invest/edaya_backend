use super::placement::Rosters;
use edaya_authorization::Actor;
use edaya_domain::{attendance::*, *};

/// All reads and writes, including the receipt, execute in one school transaction.
pub trait Attendance: Rosters {
    fn lesson(&self, id: &LessonId) -> Result<Lesson>;
    fn sheet(&self, id: &SheetId) -> Result<Option<Sheet>>;
    fn daily_sheets(&self, id: &ClassId) -> Result<Vec<Sheet>>;
    fn participants(
        &self,
        class: &ClassId,
        at: Instant,
        offering: Option<&OfferingId>,
    ) -> Result<Vec<StudentId>>;
    fn students(&self, ids: &[StudentId]) -> Result<Vec<Student>>;
    fn records(&self, id: &SheetId) -> Result<Vec<Record>>;
    fn receipt(&self, profile: &Profile, action: Action, command: &Submit)
    -> Result<Option<Sheet>>;
    fn save(
        &self,
        profile: &Profile,
        action: Action,
        command: &Submit,
        sheet: &Sheet,
    ) -> Result<()>;
}

struct Context {
    class: Class,
    starts_at: Instant,
    subject: Option<OfferingId>,
    sheet: Sheet,
}
impl Context {
    fn load(
        store: &impl Attendance,
        actor: &Actor,
        occurrence: &Occurrence,
        now: Instant,
    ) -> Result<Self> {
        let (class, starts_at, subject) = match occurrence {
            Occurrence::Daily {
                class_group_id,
                date,
            } => {
                let class = store.roster_class(class_group_id)?;
                actor.call_attendance(&class, None)?;
                (class, date.and_time(chrono::NaiveTime::MIN).and_utc(), None)
            }
            Occurrence::Lesson { lesson_session_id } => {
                let lesson = store.lesson(lesson_session_id)?;
                let class = store.roster_class(&lesson.class_group_id)?;
                actor.call_attendance(&class, Some(&lesson))?;
                (class, lesson.starts_at, Some(lesson.class_subject_id))
            }
        };
        let sheet = match store.sheet(&occurrence.key()?)? {
            Some(row) if row.school_id == class.school_id && row.class_group_id == class.id => row,
            Some(_) => return Err(Error::Forbidden),
            None => Sheet::fresh(&class, occurrence, starts_at, now)?,
        };
        Ok(Self {
            class,
            starts_at,
            subject,
            sheet,
        })
    }
    fn roster(&self, store: &impl Attendance) -> Result<Vec<StudentId>> {
        if self.sheet.submitted() {
            return Ok(self.sheet.roster_student_ids.clone());
        }
        let live = store.participants(&self.class.id, self.starts_at, self.subject.as_ref())?;
        Ok(self.sheet.roster(live))
    }
}
pub struct Call {
    pub sheet: Sheet,
    pub students: Vec<Student>,
    pub records: Vec<Record>,
}

/// Reading a submitted sheet is separate from taking a call. A homeroom
/// teacher can review their class without gaining write access to a subject.
pub fn teacher_records(
    store: &impl Attendance,
    actor: &Actor,
    occurrence: &Occurrence,
) -> Result<Vec<Record>> {
    let Occurrence::Lesson { lesson_session_id } = occurrence else {
        return Err(Error::Forbidden);
    };
    let lesson = store.lesson(lesson_session_id)?;
    let class = store.roster_class(&lesson.class_group_id)?;
    if actor.profile().kind != Kind::Teacher
        || actor.year() != Some(&class.academic_year_id)
        || !actor.class_access("ATTENDANCE_READ", &class)
    {
        return Err(Error::Forbidden);
    }
    let homeroom = actor.profile().grants.iter().any(|g| {
        g.permission == "ATTENDANCE_READ"
            && g.scopes.iter().any(
                |s| matches!(s, Scope::ClassGroup {class_group_id} if *class_group_id == class.id),
            )
    });
    if !homeroom {
        actor.call_attendance(&class, Some(&lesson))?;
    }
    let Some(sheet) = store.sheet(&occurrence.key()?)? else {
        return Ok(vec![]);
    };
    if sheet.school_id != class.school_id || sheet.class_group_id != class.id {
        return Err(Error::Forbidden);
    }
    if !sheet.submitted() {
        return Ok(vec![]);
    }
    store.records(&sheet.id)
}
pub fn call(
    store: &impl Attendance,
    actor: &Actor,
    occurrence: &Occurrence,
    now: Instant,
) -> Result<Call> {
    let context = Context::load(store, actor, occurrence, now)?;
    let ids = context.roster(store)?;
    let students = store.students(&ids)?;
    let records = store.records(&context.sheet.id)?;
    Ok(Call {
        sheet: context.sheet,
        students,
        records,
    })
}
pub fn status(
    store: &impl Attendance,
    actor: &Actor,
    occurrence: &Occurrence,
    now: Instant,
) -> Result<bool> {
    if actor.profile().kind != Kind::Teacher {
        return Err(Error::Forbidden);
    }
    Ok(Context::load(store, actor, occurrence, now)?
        .sheet
        .submitted())
}
pub fn change(
    store: &impl Attendance,
    actor: &Actor,
    action: Action,
    mut cmd: Submit,
    now: Instant,
) -> Result<Sheet> {
    cmd.normalize()?;
    let mut context = Context::load(store, actor, &cmd.occurrence, now)?;
    // Replay checks current authority before disclosing any previously saved result.
    if let Some(receipt) = store.receipt(actor.profile(), action, &cmd)? {
        return Ok(receipt);
    }
    match (context.class.attendance_mode, &cmd.occurrence) {
        (AttendanceMode::Daily, Occurrence::Lesson { .. }) => {
            return Err(Error::Conflict(
                "ATTENDANCE_MODE_MISMATCH",
                "This class takes attendance once a day".into(),
            ));
        }
        (AttendanceMode::Session, Occurrence::Daily { .. }) => {
            return Err(Error::Conflict(
                "ATTENDANCE_MODE_MISMATCH",
                "This class takes attendance per lesson".into(),
            ));
        }
        _ => (),
    }
    let roster = context.roster(store)?;
    context
        .sheet
        .apply(action, &cmd, actor.profile(), now, roster)?;
    store.save(actor.profile(), action, &cmd, &context.sheet)?;
    Ok(context.sheet)
}
pub fn overview(
    store: &impl Attendance,
    actor: &Actor,
    class_id: &ClassId,
) -> Result<(usize, Vec<Sheet>)> {
    let class = store.roster_class(class_id)?;
    if actor.profile().kind != Kind::Staff
        || !actor.class_access("ATTENDANCE_READ", &class)
        || !actor.class_access("ENROLLMENT_READ", &class)
        || actor.year().is_some_and(|y| *y != class.academic_year_id)
    {
        return Err(Error::Forbidden);
    }
    Ok((
        store.active_students(class_id)?.len(),
        store.daily_sheets(class_id)?,
    ))
}
pub fn detail(store: &impl Attendance, actor: &Actor, id: &SheetId) -> Result<Call> {
    let sheet = store.sheet(id)?.ok_or(Error::Forbidden)?;
    let class = store.roster_class(&sheet.class_group_id)?;
    if actor.profile().kind != Kind::Staff
        || !actor.class_access("ATTENDANCE_READ", &class)
        || !matches!(sheet.kind, SheetKind::Daily)
    {
        return Err(Error::Forbidden);
    }
    actor.roster(&class, None)?;
    Ok(Call {
        students: store.active_students(&class.id)?,
        records: store.records(id)?,
        sheet,
    })
}
