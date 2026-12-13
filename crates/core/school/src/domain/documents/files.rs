use crate::domain::*;
#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub school_id: SchoolId,
    pub owner_kind: String,
    pub owner_id: String,
    pub purpose: String,
    pub file_name: String,
    pub storage_key: String,
    pub mime_type: String,
    pub size_bytes: u32,
    pub status: String,
    pub uploaded_by_id: ActorId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Intent {
    pub attachment: Attachment,
    pub caller: SubjectId,
    pub role: Kind,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub expires_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Upload {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: u32,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Completion {
    pub id: String,
    pub school_id: SchoolId,
    pub owner_kind: String,
    pub owner_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub purpose: Option<String>,
    pub file_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checksum: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u32>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Clear {
    pub request_id: String,
    pub attachment_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Submission {
    pub id: String,
    pub school_id: SchoolId,
    pub student_id: StudentId,
    pub attachment_id: String,
    pub submitter_guardian_id: ActorId,
    pub status: String,
    pub version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer_staff_id: Option<ActorId>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "crate::domain::people::optional_instant"
    )]
    pub reviewed_at: Option<Instant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub created_at: Instant,
    #[serde(serialize_with = "crate::domain::serialize_instant")]
    pub updated_at: Instant,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Photo {
    pub request_id: String,
    pub student_id: StudentId,
    pub attachment_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Decision {
    pub request_id: String,
    pub submission_id: String,
    pub expected_version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejection_reason: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Portrait {
    pub student_id: StudentId,
    pub attachment_id: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Batch {
    pub photos: Vec<Portrait>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Child {
    pub student_id: StudentId,
    pub academic_year_id: YearId,
}

pub fn conflict(code: &'static str, message: &str) -> Error {
    Error::Conflict(code, message.into())
}

#[derive(Copy, Clone, PartialEq)]
pub enum Category {
    Photo,
    Asset,
    Signature,
}
pub fn category(purpose: &str) -> Result<Category> {
    match purpose {
        "teacher.signature" => Ok(Category::Signature),
        "school.logo" | "school.crest" | "school.stamp" | "school.signature" => Ok(Category::Asset),
        "guardian.portrait" | "student.portrait" | "staff.portrait" | "teacher.portrait" => {
            Ok(Category::Photo)
        }
        _ => Err(Error::Forbidden),
    }
}
pub fn component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char)
        } else {
            out.push_str(&format!("%{b:02X}"))
        }
    }
    out
}
pub fn mismatch() -> Error {
    conflict(
        "ATTACHMENT_UPLOAD_CONFLICT",
        "Completion must match the admitted upload",
    )
}
impl Upload {
    pub fn prepare(
        self,
        kind: Category,
        p: &Profile,
        max: u32,
        now: Instant,
        mut random: impl FnMut() -> String,
    ) -> Result<Intent> {
        let (owner_kind, owner_id, purpose) = match kind {
            Category::Signature => (
                "teacher".to_owned(),
                p.actor_id.to_string(),
                "teacher.signature".to_owned(),
            ),
            Category::Asset => (
                "school".to_owned(),
                p.school_id.to_string(),
                self.purpose.ok_or(Error::Invalid("Missing purpose"))?,
            ),
            Category::Photo => {
                let k = self.owner_kind.ok_or(Error::Invalid("Missing owner"))?;
                let purpose = format!("{k}.portrait");
                (
                    k,
                    self.owner_id.ok_or(Error::Invalid("Missing owner id"))?,
                    purpose,
                )
            }
        };
        if category(&purpose)? != kind {
            return Err(Error::Forbidden);
        }
        let id = self
            .attachment_id
            .unwrap_or_else(|| format!("att-{}", random()));
        let safe_name = self.file_name.replace(['/', '\\'], "");
        if safe_name.trim().is_empty()
            || [&id, &owner_id, &self.file_name, &self.mime_type]
                .iter()
                .any(|v| v.is_empty() || v.trim() != v.as_str() || v.chars().any(char::is_control))
        {
            return Err(conflict(
                "ATTACHMENT_UPLOAD_METADATA_INVALID",
                "Upload metadata must be nonempty and have no surrounding whitespace",
            ));
        }
        let mime = self.mime_type.as_str();
        let valid = match kind {
            Category::Photo => mime == "image/jpeg",
            Category::Asset => matches!(mime, "image/png" | "image/jpeg" | "image/webp"),
            Category::Signature => mime == "image/png",
        };
        let max = if kind == Category::Photo {
            max
        } else {
            1_048_576
        };
        if kind == Category::Signature && (!valid || self.size_bytes == 0 || self.size_bytes > max)
        {
            return Err(Error::Invalid("Invalid teacher signature upload"));
        }
        if !valid {
            return Err(conflict(
                "UPLOAD_MIME_TYPE_NOT_ALLOWED",
                &format!("MIME type {mime} is not allowed for {owner_kind}"),
            ));
        }
        if self.size_bytes == 0 || self.size_bytes > max {
            return Err(conflict(
                "UPLOAD_SIZE_NOT_ALLOWED",
                &format!("Upload size must be between 1 and {max} bytes"),
            ));
        }
        let storage_key = format!(
            "{}/uploads/{owner_kind}/{}/{}/{}/{}",
            component(p.school_id.as_str()),
            component(&owner_id),
            component(&id),
            random(),
            safe_name.trim()
        );
        if storage_key.len() > 1024 {
            return Err(Error::Invalid("Upload key too long"));
        }
        Ok(Intent {
            attachment: Attachment {
                id,
                school_id: p.school_id.clone(),
                owner_kind,
                owner_id,
                purpose,
                file_name: self.file_name,
                storage_key,
                mime_type: self.mime_type,
                size_bytes: self.size_bytes,
                status: "pending_upload".into(),
                uploaded_by_id: p.actor_id.clone(),
                checksum: None,
                created_at: now,
            },
            role: p.kind,
            caller: p.subject_id.clone(),
            expires_at: now + chrono::Duration::minutes(15),
        })
    }
}
impl Attachment {
    pub fn same(&self, v: &Self) -> bool {
        self.owner_kind == v.owner_kind
            && self.owner_id == v.owner_id
            && self.purpose == v.purpose
            && self.file_name == v.file_name
            && self.mime_type == v.mime_type
            && self.size_bytes == v.size_bytes
    }
    pub fn accept(&self, checksum: &str) -> Result<Self> {
        if checksum.len() != 64 || !checksum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(Error::Storage);
        }
        let file_name = self.file_name.replace(['/', '\\'], "");
        Ok(Self {
            status: "ready".into(),
            checksum: Some(checksum.into()),
            storage_key: format!(
                "{}/accepted/{}/{checksum}/{}",
                component(self.school_id.as_str()),
                component(&self.id),
                file_name.trim()
            ),
            ..self.clone()
        })
    }
    pub fn matches(&self, kind: Category, c: &Completion) -> Result<()> {
        if self.school_id != c.school_id
            || self.file_name != c.file_name
            || c.storage_key.as_ref() != Some(&self.storage_key)
            || c.size_bytes != Some(self.size_bytes)
            || c.mime_type.as_ref() != Some(&self.mime_type)
            || c.file_url.is_some()
            || c.checksum.is_some()
            || c.status.as_deref().is_some_and(|s| s != "ready")
            || if kind == Category::Asset {
                c.purpose.as_ref() != Some(&self.purpose)
            } else {
                self.owner_kind != c.owner_kind || self.owner_id != c.owner_id
            }
        {
            return Err(mismatch());
        }
        Ok(())
    }
}
impl School {
    pub fn asset(&mut self, purpose: &str) -> Result<&mut Option<String>> {
        match purpose {
            "school.logo" => Ok(&mut self.logo_attachment_id),
            "school.crest" => Ok(&mut self.crest_attachment_id),
            "school.stamp" => Ok(&mut self.stamp_attachment_id),
            "school.signature" => Ok(&mut self.signature_attachment_id),
            _ => Err(Error::Invalid("Invalid asset purpose")),
        }
    }
    pub fn set_asset(&mut self, purpose: &str, id: Option<String>) -> Result<()> {
        if id.is_none() {
            self.public_branding_purposes.retain(|v| v != purpose)
        }
        *self.asset(purpose)? = id;
        self.issuance_asset_version += 1;
        Ok(())
    }
}
impl Submission {
    pub fn change(&mut self, status: &str, staff: Option<ActorId>, now: Instant) {
        self.status = status.into();
        self.updated_at = now;
        if let Some(actor) = staff {
            self.reviewer_staff_id = Some(actor);
            self.reviewed_at = Some(now)
        }
    }
}
