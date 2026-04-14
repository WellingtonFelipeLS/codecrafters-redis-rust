use std::{
    collections::{HashMap, LinkedList, VecDeque},
    fmt::Display,
    ops::{AddAssign, SubAssign},
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::{
    sync::{RwLock, RwLockWriteGuard},
    time::Instant,
};
use tokio_condvar::Condvar;

pub type Key = String;
pub type VariableMap = Arc<RwLock<HashMap<Key, Value>>>;
pub type ListMap = Arc<RwLock<HashMap<Key, LinkedList<String>>>>;
pub type ArcCondVarNotificator = Arc<CondVarNotificator>;

pub struct CondVarNotificator {
    condvar: Condvar,
    number_of_observers: Mutex<usize>,
}

impl CondVarNotificator {
    pub fn new() -> Self {
        Self {
            condvar: Condvar::new(),
            number_of_observers: Mutex::new(0),
        }
    }

    pub fn notify(&self, number_of_notifications: usize) {
        let mut number_of_observer = self.number_of_observers.lock().unwrap();
        let non = number_of_observer.min(number_of_notifications);

        (0..non).for_each(|_| self.condvar.notify_one());

        number_of_observer.sub_assign(non);
    }

    pub fn rw_write_wait<'a, T>(
        &self,
        lock: &'a RwLock<T>,
        guard: RwLockWriteGuard<'a, T>,
    ) -> impl Future<Output = RwLockWriteGuard<'a, T>> {
        let mut number_of_observer = self.number_of_observers.lock().unwrap();
        number_of_observer.add_assign(1);
        drop(number_of_observer);

        self.condvar.rw_write_wait(lock, guard)
    }
}

pub enum VariableType {
    String(String),
    Integer(i64),
}

pub struct Value {
    value: VariableType,
    instant: Option<Instant>,
    duration: Option<Duration>,
}

impl Value {
    pub fn new(value: VariableType) -> Self {
        Self {
            value,
            instant: None,
            duration: None,
        }
    }

    pub fn with_expiration(value: VariableType, duration: Duration) -> Self {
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

    pub fn value(&self) -> &VariableType {
        &self.value
    }

    pub fn value_mut(&mut self) -> &mut VariableType {
        &mut self.value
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

    pub fn to_f32(&self) -> Option<f32> {
        self.to_string().parse::<f32>().ok()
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

pub struct Transaction(Option<VecDeque<Vec<Vec<u8>>>>);

impl Transaction {
    pub fn new() -> Self {
        Self(None)
    }

    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    pub fn open(&mut self) {
        self.0 = VecDeque::new().into()
    }

    pub fn close(&mut self) {
        self.0 = None
    }

    pub fn push(&mut self, command: Vec<Vec<u8>>) {
        if let Some(queue) = &mut self.0 {
            queue.push_back(command);
        }
    }

    pub fn pop(&mut self) -> Option<Vec<Vec<u8>>> {
        self.0.as_mut().and_then(VecDeque::pop_front)
    }
}
