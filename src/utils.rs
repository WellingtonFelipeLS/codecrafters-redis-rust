use std::{collections::HashMap, mem, sync::Arc, time::Duration};

use bytes::Bytes;
use tokio::{
    sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock},
    time::Instant,
};

pub type Key = Bytes;
pub type VariableMap = Arc<RwLock<HashMap<Key, Value>>>;
type CommandQueue = Vec<Vec<Bytes>>;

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

    pub fn variable_type(&self) -> &VariableType {
        &self.value
    }

    pub fn variable_type_mut(&mut self) -> &mut VariableType {
        &mut self.value
    }

    pub fn get_type_description(&self) -> Bytes {
        match self.value {
            VariableType::String(_) => Bytes::from_static(b"string"),
            VariableType::Integer(_) => Bytes::from_static(b"integer"),
        }
    }
}

#[derive(Clone)]
pub struct TransactionRequestSingleton(Arc<RwLock<()>>);

impl TransactionRequestSingleton {
    pub fn new() -> Self {
        Self(Arc::new(RwLock::new(())))
    }

    pub async fn get_transaction(&self) -> Transaction {
        Transaction::Closed(self.clone().0.read_owned().await)
    }
}

pub enum Transaction {
    Transition,
    Closed(OwnedRwLockReadGuard<()>),
    InExecution(OwnedRwLockWriteGuard<()>),
    Open {
        guard: OwnedRwLockReadGuard<()>,
        command_queue: CommandQueue,
    },
}

impl Transaction {
    pub fn is_open(&self) -> bool {
        !matches!(self, Self::Closed(_))
    }

    pub fn open(&mut self) {
        if let Self::Closed(guard) = mem::replace(self, Self::Transition) {
            *self = Self::Open {
                guard,
                command_queue: Vec::new(),
            }
        }
    }

    pub fn push(&mut self, command: Vec<Bytes>) {
        if let Self::Open { command_queue, .. } = self {
            command_queue.push(command);
        }
    }

    pub async fn start(&mut self) -> Option<CommandQueue> {
        if let Self::Open {
            guard,
            command_queue,
        } = mem::replace(self, Self::Transition)
        {
            let lock = OwnedRwLockReadGuard::rwlock(&guard).clone();

            drop(guard);

            *self = Self::InExecution(lock.write_owned().await);

            Some(command_queue)
        } else {
            None
        }
    }

    pub fn close(&mut self) {
        if let Self::InExecution(guard) = mem::replace(self, Self::Transition) {
            *self = Self::Closed(guard.downgrade());
        }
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
