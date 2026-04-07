use std::{
    collections::{HashMap, LinkedList},
    fmt::Display,
    sync::Arc,
    time::Duration,
};

use tokio::{sync::Mutex, time::Instant};

pub type Key = String;
pub type VariableMap = Arc<Mutex<HashMap<Key, Value>>>;
pub type ListMap = Arc<Mutex<HashMap<Key, LinkedList<String>>>>;

pub struct Value {
    value: String,
    instant: Option<Instant>,
    duration: Option<Duration>,
}

impl Value {
    pub fn new(value: String) -> Self {
        Self {
            value,
            instant: None,
            duration: None,
        }
    }

    pub fn with_expiration(value: String, duration: Duration) -> Self {
        Self {
            value,
            instant: Some(Instant::now()),
            duration: Some(duration),
        }
    }

    pub fn is_expired(&self) -> bool {
        if let (Some(instant), Some(duration)) = (self.instant, self.duration) {
            instant.elapsed() >= duration
        } else {
            false
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        self.value.as_bytes()
    }
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct AsciiString<'a>(&'a [u8]);

impl<'a> AsciiString<'a> {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn to_usize(&self) -> Option<usize> {
        self.0.iter().try_fold(0, |acc, &x| {
            if !x.is_ascii_digit() {
                None
            } else {
                Some(acc * 10 + (x - b'0') as usize)
            }
        })
    }

    pub fn to_i64(&self) -> Option<i64> {
        let is_negative = matches!(self.0.first(), Some(b'-'));

        self.0
            .iter()
            .skip(if is_negative { 1 } else { 0 })
            .try_fold(0, |acc, &x| {
                if !x.is_ascii_digit() {
                    None
                } else {
                    Some(acc * 10 + (x - b'0') as i64)
                }
            })
            .map(|x| if is_negative { -x } else { x })
    }

    pub fn to_bytes(&self) -> &[u8] {
        self.0
    }
}

impl<'a> Display for AsciiString<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            self.0.iter().map(|&x| x as char).collect::<String>()
        )
    }
}

impl<'a> From<&'a [u8]> for AsciiString<'a> {
    fn from(value: &'a [u8]) -> Self {
        Self(value)
    }
}
