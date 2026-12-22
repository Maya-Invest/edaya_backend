//! Keep instructions outside the table. Input prompts appear on selection
//! and never become records when a school uploads the workbook.
use crate::{escape::escaped, tabular::limits::ROWS};
use serde_json::Value;
use std::fmt::Write;

pub(super) fn text_column(key: &str) -> bool {
    key.ends_with("_id")
        || key.ends_with("_ids")
        || key.ends_with("identifier")
        || key.ends_with("_identifiers")
        || matches!(
            key,
            "reference" | "phone" | "alternative_phone" | "short_name"
        )
}

pub(super) fn width(key: &str) -> usize {
    let min = match key {
        "_issues" => 64,
        "row_id" | "target_id" | "source_id" | "notes" | "description" => 40,
        "email" | "source_full_name" => 32,
        _ => 20,
    };
    (key.chars().count() + 5).clamp(min, 64)
}

// Use only known headers and fixed strings. School-provided column names
// and values must never be interpolated into validation formulas.
fn hint(key: &str) -> Option<(&'static str, Option<&'static str>)> {
    let prompt = match key {
        "row_id" => {
            "Laissez vide au premier envoi. Conservez cet ID pour corriger la ligne. / Leave blank on first upload. Keep this ID when correcting a row."
        }
        "target_id" => {
            "Pour modifier une fiche, conservez son ID exporté. / Keep the exported record ID for updates."
        }
        "source_id" => {
            "Clé stable et facultative de votre système. / Optional stable key from your system."
        }
        "on_existing" => {
            return Some((
                "S ignorer / skip • M fusionner / merge • O écraser / overwrite. Vide = choix de la session. / Blank uses the session setting.",
                Some("S,M,O"),
            ));
        }
        "first_name" => {
            "Prénom requis à la création, sauf pour les tuteurs. / First name required for new records except guardians. • Aya"
        }
        "last_name" => {
            "Nom de famille requis à la création. / Last name required for new records. • Kouamé"
        }
        "source_full_name" => {
            "Nom complet dans le fichier d’origine. / Full name in the source file."
        }
        "name" => "Nom requis à la création. / Name required for new records.",
        "short_name" => "Nom abrégé / Short name • MAT",
        "identifier" => {
            "Matricule unique, conservé en texte. / Unique identifier stored as text. • 00123"
        }
        "class_name" => {
            "Nom exact de la classe pour cette année scolaire. / Exact class name for this school year. • 6ème 1"
        }
        "subject_name" | "subject_short_name" => {
            "Précisez le niveau ou la classe pour retrouver la matière. / Supply the grade or class to identify the subject."
        }
        "enrollment_effective_date" => {
            "Inscription ou changement de classe sans date de session / Enrollment or class change without a session date • 2026-09-15"
        }
        "birth_date" | "entry_date" | "starts_at" | "ends_at" | "due_date" | "payment_date" => {
            "Date au format AAAA-MM-JJ / Date in YYYY-MM-DD format • 2026-09-15"
        }
        "student_ids"
        | "student_identifiers"
        | "discipline_ids"
        | "discipline_names"
        | "discipline_short_names" => {
            "Séparez les valeurs par un point-virgule. / Separate values with a semicolon."
        }
        "phone" | "alternative_phone" => {
            "Téléphone avec indicatif / Phone with country code • +2250102030405"
        }
        "reference" => "Référence unique du paiement / Unique payment reference • REC-001",
        "amount" => "Montant entier sans devise. / Whole amount without currency symbol. • 12500",
        "capacity" => "Nombre de places disponibles au total. / Total number of seats. • 30",
        "method" => {
            return Some((
                "Mode de paiement / Payment method",
                Some("cash,card,bank_transfer,mobile_money,other"),
            ));
        }
        "complete_collection" => {
            return Some((
                "En mode O, true remplace tous les liens du tuteur, y compris les suppressions. / In mode O, true replaces all guardian links and removes omitted links.",
                Some("true,false"),
            ));
        }
        "is_active"
        | "is_optional"
        | "is_repeating"
        | "is_primary"
        | "is_billing_contact"
        | "legal_guardian"
        | "can_pickup"
        | "is_offered"
        | "receives_academic_reports"
        | "receives_attendance_alerts"
        | "email_notifications_enabled"
        | "sms_notifications_enabled"
        | "push_notifications_enabled" => {
            return Some(("true = oui / yes • false = non / no", Some("true,false")));
        }
        "_issues" => {
            "Corrigez les colonnes indiquées puis remplacez le fichier initial. / Correct the indicated columns and replace the original file."
        }
        "_outcome" | "_source_file" | "_source_row" => {
            "Pour information uniquement. / For information only."
        }
        _ if key.starts_with('_') && key.ends_with("_label") => {
            "Libellé indicatif. La référence utilise l’ID exporté. / Informational label. The reference uses the exported ID."
        }
        _ if key.ends_with("_id") => {
            "Utilisez l’ID exporté de la fiche liée ou sa référence lisible. / Use the related record’s exported ID or its readable reference."
        }
        _ if key.ends_with("_identifier") => {
            "Matricule de la personne associée / Related person’s identifier • 00123"
        }
        _ if key.ends_with("_name") => "Utilisez un libellé existant. / Use an existing name.",
        _ => return None,
    };
    Some((prompt, None))
}

pub(super) fn prompts(xml: &mut String, headers: &[Value], columns: &[String]) -> std::fmt::Result {
    let rules = headers.iter().zip(columns).filter_map(|(key, col)| {
        let key = key.as_str()?;
        let (prompt, list) = hint(key)?;
        Some((col, key, prompt, list))
    });
    let count = rules.clone().count();
    if count == 0 {
        return Ok(());
    }
    write!(xml, r#"<dataValidations count="{count}">"#)?;
    for (col, key, prompt, list) in rules {
        // Dropdowns are hints. The server also accepts localized aliases.
        let kind = if list.is_some() { "list" } else { "none" };
        let title = if key.len() <= 32 { key } else { "EDaya" };
        write!(
            xml,
            r#"<dataValidation type="{kind}" allowBlank="1" showInputMessage="1" showErrorMessage="0" promptTitle="{}" prompt="{}" sqref="{col}2:{col}{ROWS}">"#,
            escaped(title),
            escaped(prompt)
        )?;
        if let Some(options) = list {
            write!(xml, r#"<formula1>"{options}"</formula1>"#)?;
        }
        xml.push_str("</dataValidation>");
    }
    xml.push_str("</dataValidations>");
    Ok(())
}
