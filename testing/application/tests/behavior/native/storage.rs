use super::*;
use edaya_application::files::{self, AttachmentCopy, BlobStorage};
use edaya_school::{
    domain::documents::files::{Attachment, Category, Completion},
    services::documents::files::{Finished, complete, reserve_copy},
};
use std::{cell::RefCell, collections::HashMap};

#[derive(Default)]
pub(super) struct Bucket(RefCell<HashMap<String, Vec<u8>>>);
impl Bucket {
    pub fn put(&self, key: &str, bytes: &[u8]) {
        self.0.borrow_mut().insert(key.into(), bytes.to_vec());
    }
}
impl BlobStorage for Bucket {
    async fn read(&self, file: &Attachment) -> Result<Vec<u8>> {
        self.0
            .borrow()
            .get(&file.storage_key)
            .cloned()
            .ok_or(Error::Missing)
    }
    async fn write(&self, key: &str, _: &str, bytes: Vec<u8>) -> Result<()> {
        self.0.borrow_mut().insert(key.into(), bytes);
        Ok(())
    }
    async fn delete(&self, key: &str) -> Result<()> {
        self.0.borrow_mut().remove(key);
        Ok(())
    }
}

struct Transfer<'a, 'b> {
    db: &'a mut Connection,
    storage: &'a Bucket,
    scope: &'a dyn Fn() -> Result<Scope<'b>>,
    kind: Category,
    id: &'a str,
    request: Option<&'a Completion>,
}
impl Transfer<'_, '_> {
    // Resolve the live membership in every transaction, including after the copy.
    fn complete(&mut self, hash: Option<&str>) -> Result<Finished> {
        let scope = (self.scope)()?;
        transaction(self.db, |tx| {
            let repo = Store::open(tx, scope.school)?;
            scope.command(&repo, |s| {
                complete(&repo, s, self.kind, self.id, self.request, hash, clock())
            })
        })
    }
}

impl AttachmentCopy for Transfer<'_, '_> {
    type Error = Error;
    type Output = Value;
    fn storage(&self) -> &impl BlobStorage {
        self.storage
    }
    async fn reserve(&mut self, id: &str, hash: &str) -> Result<()> {
        let scope = (self.scope)()?;
        transaction(self.db, |tx| {
            let repo = Store::open(tx, scope.school)?;
            reserve_copy(&repo, &scope.authorize(&repo)?, id, hash, clock())
        })
    }
    async fn attach(&mut self, hash: String) -> Result<Value> {
        Ok(render(self.complete(Some(&hash))?))
    }
}
fn render(result: Finished) -> Value {
    match result {
        Finished::Ready(a) => json!(a),
        Finished::Teacher(t) => json!(t),
        Finished::Copy(_) => panic!("verified attachment requested a second copy"),
    }
}

pub(super) fn finish<'b>(
    db: &mut Connection,
    storage: &Bucket,
    scope: impl Fn() -> Result<Scope<'b>>,
    op: Op,
    body: Value,
) -> Result<Value> {
    let request: Option<Completion> =
        (op == Op::FinishAsset).then(|| from_value(body.clone()).unwrap());
    let (kind, id) = match &request {
        Some(a) => (Category::Asset, a.id.as_str()),
        None => (Category::Signature, body["attachmentId"].as_str().unwrap()),
    };
    let mut transfer = Transfer {
        db,
        storage,
        scope: &scope,
        kind,
        id,
        request: request.as_ref(),
    };
    Ok(match transfer.complete(None)? {
        Finished::Copy(a) => block_on(files::copy(&mut transfer, &a))?,
        ready => render(ready),
    })
}
