use std::{
    collections::{HashMap, LinkedList},
    ops::{AddAssign, SubAssign},
    sync::{Arc, Mutex},
    time::Duration,
};

use bytes::Bytes;
use tokio::{
    sync::{RwLock, RwLockWriteGuard},
    time::Instant,
};
use tokio_condvar::Condvar;

pub type Key = Bytes;
pub type VariableMap = Arc<RwLock<HashMap<Key, Value>>>;
pub type ListMap = Arc<RwLock<HashMap<Key, LinkedList<Bytes>>>>;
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
    String(Bytes),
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

    pub fn get_type_description(&self) -> Bytes {
        match self.value {
            VariableType::String(_) => Bytes::from_static(b"string"),
            VariableType::Integer(_) => Bytes::from_static(b"integer"),
        }
    }
}

pub struct Transaction(Option<Vec<Vec<Bytes>>>);

impl Transaction {
    pub fn new() -> Self {
        Self(None)
    }

    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    pub fn open(&mut self) {
        self.0 = Some(Vec::new())
    }

    pub fn push(&mut self, command: Vec<Bytes>) {
        if let Some(queue) = &mut self.0 {
            queue.push(command);
        }
    }

    pub fn close(&mut self) -> Option<Vec<Vec<Bytes>>> {
        self.0.take()
    }
}

pub fn get_f64(slice: Bytes) -> Option<f64> {
    slice
        .iter()
        .map(|&x| x as char)
        .collect::<String>()
        .parse::<f64>()
        .ok()
}

pub fn get_usize(slice: Bytes) -> Option<usize> {
    slice.iter().try_fold(0, |acc, byte| {
        if byte.is_ascii_digit() {
            Some(acc * 10 + (byte - b'0') as usize)
        } else {
            None
        }
    })
}

pub fn get_i64(slice: Bytes) -> Option<i64> {
    let (skip, multiplier) = match slice.first() {
        Some(b'+') => (1, 1),
        Some(b'-') => (1, -1),
        _ => (0, 1),
    };

    slice
        .iter()
        .skip(skip)
        .try_fold(0, |acc, byte| {
            if byte.is_ascii_digit() {
                Some(acc * 10 + (byte - b'0') as i64)
            } else {
                None
            }
        })
        .map(|x| x * multiplier)
}
pub fn usize_to_ascii_digit_bytes(value: usize) -> Vec<u8> {
    if value == 0 {
        return vec![b'0'];
    }
    let mut bytes = Vec::new();
    let mut quot = value;
    let mut rem;

    while quot != 0 {
        rem = quot % 10;
        quot /= 10;

        bytes.push(rem as u8 + b'0');
    }

    bytes.reverse();

    bytes
}

pub fn i64_to_ascii_digit_bytes(value: i64) -> Vec<u8> {
    if value == 0 {
        return vec![b'0'];
    }
    let mut bytes = Vec::new();
    let mut quot = value;
    let mut rem;

    while quot != 0 {
        rem = quot % 10;
        quot /= 10;

        bytes.push(rem as u8 + b'0');
    }

    if value < 0 {
        bytes.push(b'-');
    }

    bytes.reverse();

    bytes
}
