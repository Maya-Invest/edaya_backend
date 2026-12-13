use super::*;
use edaya_school::domain::imports::Table;
use serde_json::json;

fn download(q: Fields, table: Table, name: String) -> Result<Value> {
    let format =
        q.0.get("format")
            .map_or(Some("xlsx"), Value::as_str)
            .ok_or(Error::Invalid("Invalid format"))?;
    let mime = match format {
        "csv" => "text/csv",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => return Err(Error::Invalid("Invalid format")),
    };
    // Move the cells into the Worker envelope. Serializing them through
    // json! would clone every string in a large correction report.
    let mut out = json!({"fileName":format!("{name}.{format}"),"contentType":mime,"format":format});
    out["headers"] = Value::Array(table.headers.into_iter().map(Value::String).collect());
    out["rows"] = Value::Array(table.rows.into_iter().map(Value::Array).collect());
    Ok(out)
}

pub(super) fn template(a: &Actor, q: Fields) -> Result<Value> {
    q.check(&["type", "format"])?;
    let table = app::template(a, q.read("type")?)?;
    let name = format!("{}-v2", q.string("type")?);
    download(q, table, name)
}
pub(super) fn report(repo: &impl Imports, a: &Actor, q: Fields) -> Result<Value> {
    let id = q.batch(&["fileId", "format"])?;
    let file = q.string("fileId")?;
    download(
        q,
        app::report(repo, a, id, file)?,
        format!("corrections-{file}"),
    )
}
pub(super) fn export(repo: &impl Imports, a: &Actor, q: Fields, at: Instant) -> Result<Value> {
    q.check(&["type", "format", "after", "limit", "academicYearId"])?;
    let limit = q.limit(100, 500)?;
    let (table, next) = app::export(
        repo,
        a,
        q.read("type")?,
        q.read("academicYearId")?,
        q.optional("after")?,
        limit,
        at,
    )?;
    let name = format!("{}-v2", q.string("type")?);
    let mut out = download(q, table, name)?;
    out["nextCursor"] = next.map_or(Value::Null, Value::String);
    Ok(out)
}
