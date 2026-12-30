use crate::{Sql, Store};
use chrono::SecondsFormat;
use edaya_kernel::{
    Error, Instant, Result,
    delivery::{
        self,
        inspection::{DeliveryLookup, InspectionStore},
    },
};

pub struct PlatformStore<D>(pub(super) Store<D>);
impl<D: Sql> PlatformStore<D> {
    pub fn new(db: D) -> Self {
        Self(Store(db, None))
    }
    pub(super) fn count(&self, sql: &str, args: &[&str]) -> Result<u64> {
        self.0.query(sql, args)?.pop().ok_or(Error::Storage)
    }
}

pub(super) fn iso(at: Instant) -> String {
    at.to_rfc3339_opts(SecondsFormat::Millis, true)
}

impl<D: Sql> DeliveryLookup for PlatformStore<D> {
    fn delivery(&self, id: &str) -> Result<Option<delivery::Delivery>> {
        self.0.delivery(id)
    }
}

impl<D: Sql> InspectionStore for PlatformStore<D> {
    fn scan(
        &self,
        q: &delivery::Filter,
        offset: u32,
        limit: u32,
    ) -> Result<Vec<delivery::Delivery>> {
        self.0.scan(q, offset, limit)
    }
}
