use std::{
    collections::{HashMap, LinkedList},
    ops::SubAssign,
    sync::{Arc, Mutex},
    time::Duration,
};

use bytes::Bytes;
use tokio::sync::{RwLock, RwLockWriteGuard};
use tokio_condvar::Condvar;

pub type ListMapKey = Bytes;
pub type ListMapValue = Arc<RwLock<LinkedList<Bytes>>>;

#[derive(Default)]
struct AvailabilityCondVar {
    condvar: Condvar,
    number_of_observers: Mutex<usize>,
}

impl AvailabilityCondVar {
    fn notify(&self, number_of_notifications: usize) {
        let mut number_of_observer = self.number_of_observers.lock().unwrap();
        let non = number_of_observer.min(number_of_notifications);

        (0..non).for_each(|_| self.condvar.notify_one());

        number_of_observer.sub_assign(non);
    }

    fn rw_write_wait<'a, T>(
        &self,
        lock: &'a RwLock<T>,
        guard: RwLockWriteGuard<'a, T>,
    ) -> impl Future<Output = RwLockWriteGuard<'a, T>> {
        *self.number_of_observers.lock().unwrap() += 1;

        self.condvar.rw_write_wait(lock, guard)
    }

    async fn rw_write_wait_with_timeout<'a, T>(
        &self,
        lock: &'a RwLock<T>,
        guard: RwLockWriteGuard<'a, T>,
        timeout: f64,
    ) -> Option<RwLockWriteGuard<'a, T>> {
        *self.number_of_observers.lock().unwrap() += 1;

        let timeout_result = tokio::time::timeout(
            Duration::from_secs_f64(timeout),
            self.condvar.rw_write_wait(lock, guard),
        )
        .await;

        match timeout_result {
            Ok(lock) => Some(lock),
            Err(_) => {
                let mut number_of_observer = self.number_of_observers.lock().unwrap();
                *number_of_observer = number_of_observer.saturating_sub(1);
                None
            }
        }
    }
}

pub struct ListMap {
    lists: RwLock<HashMap<ListMapKey, ListMapValue>>,
    availability_condvars: RwLock<HashMap<ListMapKey, Arc<AvailabilityCondVar>>>,
}

impl ListMap {
    pub fn new() -> Self {
        Self {
            lists: RwLock::new(HashMap::new()),
            availability_condvars: RwLock::new(HashMap::new()),
        }
    }

    pub async fn insert_list(&self, key: ListMapKey, value: LinkedList<Bytes>) {
        self.lists
            .write()
            .await
            .entry(key.clone())
            .or_insert(Arc::new(RwLock::new(value)));

        self.availability_condvars
            .write()
            .await
            .entry(key)
            .or_default();
    }

    pub fn list_read_lock(
        &self,
    ) -> impl Future<Output = tokio::sync::RwLockReadGuard<'_, HashMap<ListMapKey, ListMapValue>>>
    {
        self.lists.read()
    }

    pub async fn notify(&self, key: &ListMapKey, number_of_notifications: usize) {
        if let Some(availability_condvar) = self.availability_condvars.read().await.get(key) {
            availability_condvar.notify(number_of_notifications);
        }
    }

    pub async fn subscribe<'a>(
        &self,
        key: &ListMapKey,
        lock: &'a ListMapValue,
        guard: RwLockWriteGuard<'a, LinkedList<Bytes>>,
    ) -> Option<RwLockWriteGuard<'a, LinkedList<Bytes>>> {
        let condvar = self.availability_condvars.read().await.get(key).cloned()?;

        condvar.rw_write_wait(lock, guard).await.into()
    }

    pub async fn subscribe_with_timeout<'a>(
        &self,
        key: &ListMapKey,
        lock: &'a ListMapValue,
        guard: RwLockWriteGuard<'a, LinkedList<Bytes>>,
        timeout: f64,
    ) -> Option<RwLockWriteGuard<'a, LinkedList<Bytes>>> {
        let condvar = self.availability_condvars.read().await.get(key).cloned()?;

        condvar
            .rw_write_wait_with_timeout(lock, guard, timeout)
            .await
    }
}
