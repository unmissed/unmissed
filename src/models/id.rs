//! Public IDs: a type prefix, an underscore and a UUID v7 in 26 lowercase Crockford base32
//! characters, like `src_01jf3k8v9q2w7x4m5n6p8r0t1y`, as TypeID spells them. The database keeps
//! the UUID in a native `uuid` column, and only this file turns one into the other.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::marker::PhantomData;
use std::str::FromStr;
use std::sync::{Mutex, PoisonError};

use laravel::db::{AnyRow, Decode, Nullable, Value};
use laravel::model::{KeySource, ModelKey};
use laravel::str::{self, Uuid};
use laravel::url::RouteParam;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::models::{
    Alert, ApiToken, AuditEntry, Connection, Delivery, DeliveryAttempt, Destination, Invite, OauthCode, OauthGrant,
    OauthToken, Source, User, Webhook,
};

/// A record whose ID people see, and what its IDs start with.
pub trait Prefixed {
    /// Written before the underscore, like `src`.
    const PREFIX: &'static str;
    /// What it is, with its article, like "a source".
    const NOUN: &'static str;
}

/// Every kind of ID, so a mix-up can say which kind it got.
const KINDS: [(&str, &str); 14] = [
    kind::<Alert>(),
    kind::<ApiToken>(),
    kind::<AuditEntry>(),
    kind::<Connection>(),
    kind::<Delivery>(),
    kind::<DeliveryAttempt>(),
    kind::<Destination>(),
    kind::<Invite>(),
    kind::<OauthCode>(),
    kind::<OauthGrant>(),
    kind::<OauthToken>(),
    kind::<Source>(),
    kind::<User>(),
    kind::<Webhook>(),
];

const fn kind<M: Prefixed>() -> (&'static str, &'static str) {
    (M::PREFIX, M::NOUN)
}

const ALPHABET: &[u8; 32] = b"0123456789abcdefghjkmnpqrstvwxyz";
const SUFFIX_LEN: usize = 26;

/// The ID of an `M`. Only an ID with `M`'s prefix parses, so one kind can't pass for another.
pub struct Id<M> {
    uuid: Uuid,
    kind: PhantomData<fn() -> M>,
}

impl<M> Id<M> {
    pub fn from_uuid(uuid: Uuid) -> Self {
        Self {
            uuid,
            kind: PhantomData,
        }
    }

    pub fn uuid(&self) -> Uuid {
        self.uuid
    }
}

/// A UUID v7 that sorts after the last one this process made. Two made in the same millisecond
/// would otherwise sort at random, and a webhook received a moment after another could list, page
/// or stream before it.
fn next_uuid() -> Uuid {
    static LAST: Mutex<u128> = Mutex::new(0);
    const RANDOM_BITS: u128 = (1 << 62) - 1;

    let fresh = str::uuid7().as_u128();
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let next = if fresh > *last || *last & RANDOM_BITS == RANDOM_BITS {
        fresh
    } else {
        *last + 1
    };
    *last = next;

    Uuid::from_u128(next)
}

impl<M: Prefixed> Id<M> {
    /// A new ID, ordered by when it was made.
    pub fn new() -> Self {
        Self::from_uuid(next_uuid())
    }

    pub fn parse(text: &str) -> Result<Self, InvalidId> {
        let invalid = |found| InvalidId {
            expected: M::NOUN,
            prefix: M::PREFIX,
            found,
        };
        let Some((prefix, suffix)) = text.rsplit_once('_') else {
            return Err(invalid(None));
        };
        let Some(uuid) = decode(suffix) else {
            return Err(invalid(None));
        };
        if prefix != M::PREFIX {
            let found = KINDS.iter().find(|(known, _)| *known == prefix).map(|(_, noun)| *noun);
            return Err(invalid(found));
        }

        Ok(Self::from_uuid(uuid))
    }
}

/// Whether `text` is an ID of any kind, like `dst_01jf3k8v9q2w7x4m5n6p8r0t1y`.
pub fn is_any(text: &str) -> bool {
    text.rsplit_once('_')
        .is_some_and(|(prefix, suffix)| KINDS.iter().any(|(known, _)| *known == prefix) && decode(suffix).is_some())
}

impl<M: Prefixed> Default for Id<M> {
    fn default() -> Self {
        Self::new()
    }
}

/// An ID that didn't parse, saying what was expected in words people can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvalidId {
    expected: &'static str,
    prefix: &'static str,
    found: Option<&'static str>,
}

impl fmt::Display for InvalidId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            expected,
            prefix,
            found,
        } = self;
        match found {
            Some(found) => write!(formatter, "That's {found} ID. Pass {expected} ID, like {prefix}_…"),
            None => write!(formatter, "That isn't {expected} ID. Pass one like {prefix}_…"),
        }
    }
}

impl std::error::Error for InvalidId {}

fn encode(uuid: Uuid) -> String {
    let value = uuid.as_u128();
    (0..SUFFIX_LEN)
        .map(|index| {
            let shift = 5 * (SUFFIX_LEN - 1 - index);
            ALPHABET[((value >> shift) & 31) as usize] as char
        })
        .collect()
}

fn decode(suffix: &str) -> Option<Uuid> {
    if suffix.len() != SUFFIX_LEN || !suffix.starts_with(|first: char| ('0'..='7').contains(&first)) {
        return None;
    }
    let mut value: u128 = 0;
    for byte in suffix.bytes() {
        let digit = ALPHABET.iter().position(|letter| *letter == byte)?;
        value = (value << 5) | digit as u128;
    }

    Some(Uuid::from_u128(value))
}

impl<M: Prefixed> fmt::Display for Id<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}_{}", M::PREFIX, encode(self.uuid))
    }
}

impl<M: Prefixed> fmt::Debug for Id<M> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, formatter)
    }
}

impl<M: Prefixed> FromStr for Id<M> {
    type Err = InvalidId;

    fn from_str(text: &str) -> Result<Self, InvalidId> {
        Self::parse(text)
    }
}

impl<M> Clone for Id<M> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<M> Copy for Id<M> {}

impl<M> PartialEq for Id<M> {
    fn eq(&self, other: &Self) -> bool {
        self.uuid == other.uuid
    }
}

impl<M> Eq for Id<M> {}

impl<M> PartialOrd for Id<M> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl<M> Ord for Id<M> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.uuid.cmp(&other.uuid)
    }
}

impl<M> Hash for Id<M> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.uuid.hash(state);
    }
}

impl<M: Prefixed> Serialize for Id<M> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de, M: Prefixed> Deserialize<'de> for Id<M> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(IdVisitor(PhantomData))
    }
}

struct IdVisitor<M>(PhantomData<fn() -> M>);

impl<M: Prefixed> Visitor<'_> for IdVisitor<M> {
    type Value = Id<M>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{} ID, like {}_…", M::NOUN, M::PREFIX)
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Id<M>, E> {
        Id::parse(text).map_err(E::custom)
    }

    fn visit_i64<E: de::Error>(self, _: i64) -> Result<Id<M>, E> {
        Err(E::custom(Id::<M>::parse("").unwrap_err()))
    }

    fn visit_u64<E: de::Error>(self, _: u64) -> Result<Id<M>, E> {
        Err(E::custom(Id::<M>::parse("").unwrap_err()))
    }
}

impl<M: Prefixed> JsonSchema for Id<M> {
    fn schema_name() -> Cow<'static, str> {
        Cow::Owned(format!("{}_id", M::PREFIX))
    }

    fn inline_schema() -> bool {
        true
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string" })
    }
}

impl<M: Prefixed> RouteParam for Id<M> {
    fn to_route_param(&self) -> String {
        self.to_string()
    }
}

impl<M> From<Id<M>> for Value<'_> {
    fn from(id: Id<M>) -> Self {
        Value::Uuid(Some(id.uuid))
    }
}

impl<'a, M> From<&'a Id<M>> for Value<'a> {
    fn from(id: &'a Id<M>) -> Self {
        Value::Uuid(Some(id.uuid))
    }
}

impl<'a, M> From<&&'a Id<M>> for Value<'a> {
    fn from(id: &&'a Id<M>) -> Self {
        Value::Uuid(Some(id.uuid))
    }
}

impl<M> Nullable for Id<M> {
    fn null() -> Value<'static> {
        <Uuid as Nullable>::null()
    }
}

impl<M> Decode for Id<M> {
    fn decode(row: &AnyRow, index: usize) -> laravel::Result<Self> {
        Uuid::decode(row, index).map(Self::from_uuid)
    }
}

impl<M: Prefixed + 'static> ModelKey for Id<M> {
    const AGGREGATES: bool = false;

    fn source() -> KeySource<Self> {
        KeySource::Generated(Self::new())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_text() {
        let id = Id::<Source>::new();
        let text = id.to_string();

        assert!(text.starts_with("src_"));
        assert_eq!(text.len(), 4 + SUFFIX_LEN);
        assert_eq!(text.parse::<Id<Source>>().unwrap(), id);
    }

    #[test]
    fn encodes_as_typeid_does() {
        let uuid = Uuid::parse_str("01890a5d-ac96-774b-bcce-b302099a8057").unwrap();
        let id = Id::<Source>::from_uuid(uuid);

        assert_eq!(id.to_string(), "src_01h455vb4pex5vsknk084sn02q");
        assert_eq!(
            Id::<Source>::from_uuid(Uuid::nil()).to_string(),
            "src_00000000000000000000000000"
        );
        assert_eq!(
            Id::<Source>::from_uuid(Uuid::max()).to_string(),
            "src_7zzzzzzzzzzzzzzzzzzzzzzzzz"
        );
    }

    #[test]
    fn sorts_like_its_uuid() {
        let first = Id::<Webhook>::from_uuid(Uuid::from_u128(1 << 80));
        let second = Id::<Webhook>::from_uuid(Uuid::from_u128(2 << 80));

        assert!(first < second);
        assert!(first.to_string() < second.to_string());
    }

    #[test]
    fn ids_made_in_the_same_millisecond_keep_their_order() {
        let ids: Vec<Id<Source>> = (0..1000).map(|_| Id::new()).collect();

        assert!(ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(ids.iter().all(|id| id.uuid().get_version_num() == 7));
    }

    #[test]
    fn another_kind_says_which_it_is() {
        let destination = Id::<Destination>::new().to_string();

        assert_eq!(
            destination.parse::<Id<Source>>().unwrap_err().to_string(),
            "That's a destination ID. Pass a source ID, like src_…"
        );
    }

    #[test]
    fn anything_else_says_what_to_pass() {
        for text in [
            "",
            "42",
            "src",
            "src_",
            "src_01h455vb4pex5vsknk084sn02",
            "src_81h455vb4pex5vsknk084sn02q",
            "src_01h455vb4pex5vsknk084sn0iq",
            "src_01H455VB4PEX5VSKNK084SN02Q",
            "xyz_01h455vb4pex5vsknk084sn02q",
        ] {
            assert_eq!(
                text.parse::<Id<Source>>().unwrap_err().to_string(),
                "That isn't a source ID. Pass one like src_…",
                "{text}"
            );
        }
    }

    #[test]
    fn json_numbers_are_turned_away() {
        let error = serde_json::from_value::<Id<Alert>>(serde_json::json!(3)).unwrap_err();

        assert_eq!(error.to_string(), "That isn't an alert ID. Pass one like alert_…");
    }

    #[test]
    fn every_prefix_is_different() {
        for (index, (prefix, _)) in KINDS.iter().enumerate() {
            assert!(KINDS[index + 1..].iter().all(|(other, _)| other != prefix), "{prefix}");
            assert!(prefix.chars().all(|c| c.is_ascii_lowercase()), "{prefix}");
        }
    }
}
