use std::{collections::HashMap, mem, sync::Arc, time::Duration};

use bytes::Bytes;
use tokio::{
    sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock},
    time::Instant,
};

pub type Key = Bytes;
pub type VariableMap = Arc<RwLock<HashMap<Key, Value>>>;

type CommandQueue = Vec<Vec<Bytes>>;
type PermissionToRun = OwnedRwLockReadGuard<()>;
type PermissionToExecute = OwnedRwLockWriteGuard<()>;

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

    fn get_permission_to_run(&self) -> impl Future<Output = PermissionToRun> {
        self.0.clone().read_owned()
    }

    fn get_permission_to_execute(&self) -> impl Future<Output = PermissionToExecute> {
        self.0.clone().write_owned()
    }

    fn upgrade_permission(
        permission_to_run: PermissionToRun,
    ) -> impl Future<Output = PermissionToExecute> {
        let lock = PermissionToRun::rwlock(&permission_to_run).clone();

        drop(permission_to_run);

        lock.write_owned()
    }
}

#[derive(Default)]
enum InnerTransaction {
    #[default]
    Transition,
    Closed(Option<PermissionToRun>),
    InExecution(Option<PermissionToExecute>),
    Open {
        permission_to_run: Option<PermissionToRun>,
        command_queue: CommandQueue,
    },
}

pub struct Transaction(InnerTransaction);

impl Transaction {
    pub fn new() -> Self {
        Self(InnerTransaction::default())
    }

    pub fn is_open(&self) -> bool {
        matches!(self.0, InnerTransaction::Open { .. })
    }

    pub fn open(&mut self) {
        if let InnerTransaction::Closed(permission_to_run) = mem::take(&mut self.0) {
            self.0 = InnerTransaction::Open {
                permission_to_run,
                command_queue: Vec::new(),
            }
        }
    }

    pub fn discard(&mut self) -> bool {
        let prev_state = mem::take(&mut self.0);
        if let InnerTransaction::Open {
            permission_to_run, ..
        } = prev_state
        {
            self.0 = InnerTransaction::Closed(permission_to_run);
            true
        } else {
            self.0 = prev_state;
            false
        }
    }

    pub async fn wait_permission(&mut self, trs: TransactionRequestSingleton) {
        use InnerTransaction::*;

        self.0 = match mem::take(&mut self.0) {
            Transition => Closed(trs.get_permission_to_run().await.into()),
            Closed(None) => Closed(trs.get_permission_to_run().await.into()),
            InExecution(None) => InExecution(trs.get_permission_to_execute().await.into()),
            Open {
                permission_to_run: None,
                command_queue,
            } => Open {
                permission_to_run: trs.get_permission_to_run().await.into(),
                command_queue,
            },
            _ => panic!("wait_permission called before release_permission"),
        }
    }

    pub fn release_permission(&mut self) {
        use InnerTransaction::*;

        self.0 = match mem::take(&mut self.0) {
            Transition => Transition,
            Closed(_) => Closed(None),
            InExecution(_) => InExecution(None),
            Open { command_queue, .. } => Open {
                permission_to_run: None,
                command_queue,
            },
        }
    }

    pub fn push(&mut self, command: Vec<Bytes>) {
        if let InnerTransaction::Open { command_queue, .. } = &mut self.0 {
            command_queue.push(command);
        }
    }

    pub async fn start(&mut self) -> Option<CommandQueue> {
        if let InnerTransaction::Open {
            permission_to_run: Some(permission),
            command_queue,
        } = mem::take(&mut self.0)
        {
            let permission_to_execute =
                TransactionRequestSingleton::upgrade_permission(permission).await;

            self.0 = InnerTransaction::InExecution(permission_to_execute.into());

            Some(command_queue)
        } else {
            None
        }
    }

    pub fn close(&mut self) {
        if let InnerTransaction::InExecution(Some(permission_to_execute)) = mem::take(&mut self.0) {
            self.0 = InnerTransaction::Closed(permission_to_execute.downgrade().into());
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
