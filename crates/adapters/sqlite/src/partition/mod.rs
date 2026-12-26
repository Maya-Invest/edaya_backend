//! Tenant-scoped storage and typed internal addresses, shared by both SQLite drivers.
use crate::Sql;
use edaya_school::domain::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

mod quota;
mod selector;
pub(crate) mod uploads;
pub mod whatsapp;
pub use selector::Selector;
mod reference;
pub use reference::{ROWS, WATCH};
pub const SCHOOL_PROJECTIONS: &str =
    include_str!(concat!(env!("OUT_DIR"), "/school_projections.sql"));
mod lease;
pub use lease::{Lease, Ticket};
mod atomic;
pub use atomic::{DECISIONS, Prepare};
mod decision;
mod delivery;
pub use decision::Decision;
pub use delivery::{Delivery, Event, Outcome};

pub const VERSION: u8 = 1;

pub fn thread_receipt(scope: &impl Serialize) -> Result<String> {
    crate::common::digest(scope)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum Key {
    Platform,
    Account(String),
    Identifier(String, String),
    School(String),
    SchoolYear(String, String),
    SchoolFinance(String),
    SchoolNotifications(String),
    SchoolAnalytics(String),
    Conversation(String, String),
    DeliveryLimiter(String, String),
}

macro_rules! owners {
    ($($class:ident => $binding:literal),+ $(,)?)=>{
        #[derive(Debug,Clone,Copy,PartialEq,Eq)]
        pub enum Owner { $($class),+ }
        impl Owner {
            pub fn binding(self)-> &'static str {match self {$(Self::$class=>$binding),+}}
            pub fn contains(self,name:&str)->bool{
                let names=match self {$(Self::$class=>include_str!(concat!(env!("OUT_DIR"),"/",stringify!($class),".tables"))),+};
                names.split_whitespace().any(|n|n==name)
            }
            pub fn schema(self)-> &'static str {
                match self {$(Self::$class=>include_str!(concat!(env!("OUT_DIR"),"/",stringify!($class),".sql"))),+}
            }
        }
    };
}
owners! {
    Platform=>"PLATFORM", Account=>"ACCOUNTS", Identifier=>"IDENTIFIERS", School=>"SCHOOLS",
    SchoolYear=>"SCHOOL_YEARS", SchoolFinance=>"SCHOOL_FINANCE",
    SchoolNotifications=>"SCHOOL_NOTIFICATIONS", SchoolAnalytics=>"SCHOOL_ANALYTICS",
    Conversation=>"CONVERSATIONS",DeliveryLimiter=>"DELIVERY_LIMITERS",
}

pub fn valid(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 512 && !s.chars().any(char::is_control)
}

impl Key {
    /// Stable UUID-shaped reservation for a conversation opening. Scope it
    /// exactly like a command receipt, excluding the message text.
    pub fn thread(school: &str, scope: &impl Serialize) -> Result<Self> {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(crate::common::encode(&("thread/v1", school, scope))?.as_bytes());
        let mut bytes = [0; 16];
        bytes.copy_from_slice(&hash[..16]);
        let id = uuid::Builder::from_random_bytes(bytes)
            .into_uuid()
            .to_string();
        Ok(Self::Conversation(school.into(), id))
    }
    pub fn owner(&self) -> Owner {
        match self {
            Self::Platform => Owner::Platform,
            Self::Account(_) => Owner::Account,
            Self::Identifier(..) => Owner::Identifier,
            Self::School(_) => Owner::School,
            Self::SchoolYear(..) => Owner::SchoolYear,
            Self::SchoolFinance(_) => Owner::SchoolFinance,
            Self::SchoolNotifications(_) => Owner::SchoolNotifications,
            Self::SchoolAnalytics(_) => Owner::SchoolAnalytics,
            Self::Conversation(..) => Owner::Conversation,
            Self::DeliveryLimiter(..) => Owner::DeliveryLimiter,
        }
    }
    pub fn school(&self) -> Option<&str> {
        match self {
            Self::School(id)
            | Self::SchoolYear(id, _)
            | Self::SchoolFinance(id)
            | Self::SchoolNotifications(id)
            | Self::SchoolAnalytics(id)
            | Self::Conversation(id, _) => Some(id),
            _ => None,
        }
    }
    pub fn validate(&self) -> Result<()> {
        let ok = match self {
            Self::Platform => true,
            Self::Identifier(kind, digest) => {
                valid(kind)
                    && digest.len() == 64
                    && digest
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
            }
            Self::Account(id) => valid(id) && !id.contains('@'),
            Self::DeliveryLimiter(provider, quota) => valid(provider) && valid(quota),
            Self::Conversation(id, second) | Self::SchoolYear(id, second) => {
                valid(id) && valid(second)
            }
            _ => self.school().is_some_and(valid),
        };
        if ok { Ok(()) } else { Err(Error::Forbidden) }
    }
    pub fn name(&self) -> String {
        format!(
            "v{VERSION}/{}",
            serde_json::to_string(self).expect("serializable key")
        )
    }
    pub fn parse(name: &str) -> Result<Self> {
        let key: Self = serde_json::from_str(name.strip_prefix("v1/").ok_or(Error::Forbidden)?)
            .map_err(|_| Error::Forbidden)?;
        key.validate()?;
        if key.name() != name {
            return Err(Error::Forbidden);
        }
        Ok(key)
    }
    pub fn check_peer(&self, peer: &Self) -> Result<()> {
        self.validate()?;
        peer.validate()?;
        if self == peer || matches!((self.school(),peer.school()),(Some(a),Some(b)) if a!=b) {
            return Err(Error::Forbidden);
        }
        Ok(())
    }
}

/// The caller supplies a transaction. No network access is possible through this driver.
pub struct Partition<'a, D: Sql> {
    db: &'a D,
    pub key: &'a Key,
}
impl<'a, D: Sql> Partition<'a, D> {
    pub fn open(db: &'a D, key: &'a Key) -> Result<Self> {
        key.validate()?;
        let name = key.name();
        db.execute("INSERT OR IGNORE INTO object_owner VALUES(1,?,1)", &[&name])?;
        if db
            .documents(
                "SELECT name AS doc FROM object_owner WHERE slot=1 AND version=1",
                &[],
            )?
            .first()
            != Some(&name)
        {
            return Err(Error::Forbidden);
        }
        Ok(Self { db, key })
    }
    fn one<T: serde::de::DeserializeOwned>(&self, sql: &str, args: &[&str]) -> Result<Option<T>> {
        self.db
            .documents(sql, args)?
            .first()
            .map(|s| serde_json::from_str(s).map_err(|_| Error::Storage))
            .transpose()
    }
    pub fn schedule(&self, task: &str, due: i64) -> Result<()> {
        self.db.execute("INSERT INTO object_deadlines VALUES(?,?) ON CONFLICT(task) DO UPDATE SET due=min(due,excluded.due)",&[task,&due.to_string()])
    }
    pub fn complete(&self, task: &str, due: i64) -> Result<()> {
        self.db.execute(
            "DELETE FROM object_deadlines WHERE task=? AND due=?",
            &[task, &due.to_string()],
        )
    }
    pub fn deadline(&self) -> Result<Option<i64>> {
        self.one::<Option<i64>>(
            "SELECT coalesce(cast(min(d) as text),'null') AS doc FROM (SELECT min(due) d FROM object_deadlines UNION ALL SELECT due FROM (SELECT o.due FROM object_outbox o WHERE o.due>-9223372036854775808 AND NOT EXISTS (SELECT 1 FROM object_outbox prior WHERE prior.destination=o.destination AND prior.stream=o.stream AND prior.generation=o.generation AND prior.serial<o.serial AND prior.delivered IS NULL) ORDER BY o.due,o.generation,o.serial,o.event LIMIT 1))",
            &[],
        )
        .map(Option::flatten)
    }
    pub fn view(&self, source: &Key, stream: &str, resource: &str) -> Result<Option<Value>> {
        if !self.caught_up(source, stream)? {
            return Err(Error::Forbidden);
        }
        self.one(
            "SELECT payload AS doc FROM object_views WHERE source=? AND stream=? AND resource=?",
            &[&source.name(), stream, resource],
        )
    }
}
