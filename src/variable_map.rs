use std::{
    collections::{HashMap, hash_map::Entry},
    time::{Duration, Instant},
};

use bytes::Bytes;
use tokio::sync::{
    RwLock, RwLockWriteGuard,
    broadcast::{self, Receiver, Sender, error::TryRecvError},
};

pub type Key = Bytes;

#[derive(Clone)]
pub enum VariableType {
    String(Bytes),
    Integer(i64),
}

pub struct Value {
    value: VariableType,
    instant: Option<Instant>,
    duration: Option<Duration>,
    sender: Sender<bool>,
}

pub struct VariableMap(RwLock<HashMap<Key, Value>>);

pub struct WatchedVariables(Vec<Receiver<bool>>);

impl Value {
    fn new(value: VariableType) -> Self {
        Self {
            value,
            instant: None,
            duration: None,
            sender: broadcast::channel(1).0,
        }
    }

    fn with_expiration(value: VariableType, duration: Duration) -> Self {
        Self {
            value,
            instant: Some(Instant::now()),
            duration: Some(duration),
            sender: broadcast::channel(1).0,
        }
    }

    fn update(&mut self, new_value: VariableType) {
        self.value = new_value;
        self.instant = None;
        self.duration = None;
        let _ = self.sender.send(true);
    }

    fn update_with_expiration(&mut self, new_value: VariableType, new_duration: Duration) {
        self.value = new_value;
        self.instant = Some(Instant::now());
        self.duration = Some(new_duration);
        let _ = self.sender.send(true);
    }

    pub fn is_expired(&self) -> bool {
        if let (Some(instant), Some(duration)) = (self.instant, self.duration) {
            instant.elapsed() >= duration
        } else {
            false
        }
    }

    fn variable_type(&self) -> &VariableType {
        &self.value
    }

    fn variable_type_mut(&mut self) -> &mut VariableType {
        &mut self.value
    }

    pub fn get_type_description(&self) -> Bytes {
        match self.value {
            VariableType::String(_) => Bytes::from_static(b"string"),
            VariableType::Integer(_) => Bytes::from_static(b"integer"),
        }
    }

    pub fn watcher(&self) -> Receiver<bool> {
        self.sender.subscribe()
    }
}

impl VariableMap {
    pub fn new() -> Self {
        Self(RwLock::new(HashMap::new()))
    }

    pub fn read_lock(
        &self,
    ) -> impl Future<Output = tokio::sync::RwLockReadGuard<'_, HashMap<Bytes, Value>>> {
        self.0.read()
    }

    pub async fn insert(&self, key: Key, new_value: VariableType) {
        match self.0.write().await.entry(key) {
            Entry::Occupied(mut occupied_entry) => {
                occupied_entry.get_mut().update(new_value);
            }
            Entry::Vacant(vacant_entry) => {
                vacant_entry.insert(Value::new(new_value));
            }
        };
    }

    pub async fn insert_with_expiration(
        &self,
        key: Key,
        new_value: VariableType,
        duration: Duration,
    ) {
        match self.0.write().await.entry(key) {
            Entry::Occupied(mut occupied_entry) => occupied_entry
                .get_mut()
                .update_with_expiration(new_value, duration),
            Entry::Vacant(vacant_entry) => {
                vacant_entry.insert(Value::with_expiration(new_value, duration));
            }
        };
    }

    pub async fn get_variable_type_if_not_expired(&self, key: Key) -> Option<VariableType> {
        if let Some(value) = self.0.read().await.get(&key)
            && !value.is_expired()
        {
            value.variable_type().clone().into()
        } else {
            None
        }
    }

    pub async fn increment_integer_value(&self, key: Key) -> VariableType {
        let mut write_lock = self.0.write().await;

        let value = Self::initialize_integer_value(&mut write_lock, key);

        match value.variable_type_mut() {
            VariableType::Integer(integer) => {
                *integer += 1;
                VariableType::Integer(*integer)
            }
            x => x.clone(),
        }
    }

    pub async fn watch(&self, key: Key, watched_variables: &mut WatchedVariables) {
        let read_lock = self.read_lock().await;

        if let Some(watcher) = read_lock.get(&key).map(Value::watcher) {
            watched_variables.0.push(watcher);
        } else {
            drop(read_lock);

            let watcher = self.insert_placeholder(key, VariableType::Integer(0)).await;

            watched_variables.0.push(watcher);
        }
    }

    fn initialize_integer_value<'a>(
        write_lock: &'a mut RwLockWriteGuard<'_, HashMap<Key, Value>>,
        key: Key,
    ) -> &'a mut Value {
        write_lock
            .entry(key.clone())
            .and_modify(|value| {
                if value.is_expired() {
                    *value = Value::new(VariableType::Integer(0));
                }
            })
            .or_insert(Value::new(VariableType::Integer(0)))
    }

    async fn insert_placeholder(&self, key: Key, placeholder: VariableType) -> Receiver<bool> {
        self.0
            .write()
            .await
            .entry(key)
            .or_insert(Value::with_expiration(placeholder, Duration::ZERO))
            .watcher()
    }
}

impl WatchedVariables {
    pub fn new() -> Self {
        Self(Vec::new())
    }

    pub fn unwatch(&mut self) {
        self.0.clear();
    }

    pub fn has_changed(&mut self) -> bool {
        self.0
            .iter_mut()
            .any(|x| matches!(x.try_recv(), Ok(_) | Err(TryRecvError::Closed)))
    }
}
