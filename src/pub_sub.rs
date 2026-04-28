use std::{collections::HashMap, sync::Arc};

use bytes::Bytes;
use tokio::{
    sync::{
        RwLock,
        mpsc::UnboundedSender,
        watch::{self, Receiver, Sender},
    },
    task::JoinHandle,
};

use crate::resp_parser::RespType;

#[derive(Clone)]
pub struct PubSubServer(Arc<RwLock<HashMap<Bytes, Sender<RespType>>>>);

pub struct PubSubClient {
    subscriptions: HashMap<Bytes, JoinHandle<()>>,
    pub_sub_manager: PubSubServer,
    sender: UnboundedSender<RespType>,
}

impl PubSubServer {
    pub fn new() -> Self {
        Self(Arc::new(RwLock::new(HashMap::new())))
    }

    async fn subscribe(&self, channel: Bytes) -> Receiver<RespType> {
        let read_lock = self.0.read().await;

        if read_lock.contains_key(&channel) {
            read_lock.get(&channel).map(|x| x.subscribe()).unwrap()
        } else {
            drop(read_lock);

            let mut write_lock = self.0.write().await;

            write_lock
                .entry(channel.clone())
                .or_insert_with(|| watch::channel(RespType::Null).0)
                .subscribe()
        }
    }

    pub async fn publish(&self, channel: Bytes, message: RespType) -> usize {
        let read_lock = self.0.read().await;

        let tx = if read_lock.contains_key(&channel) {
            read_lock.get(&channel).cloned().unwrap()
        } else {
            drop(read_lock);

            let mut write_lock = self.0.write().await;

            write_lock
                .entry(channel.clone())
                .or_insert_with(|| watch::channel(RespType::Null).0)
                .clone()
        };

        let _ = tx.send(message);

        tx.receiver_count()
    }

    pub fn pub_sub_client_factory(self, sender: UnboundedSender<RespType>) -> PubSubClient {
        PubSubClient {
            subscriptions: HashMap::new(),
            pub_sub_manager: self,
            sender,
        }
    }
}

impl PubSubClient {
    pub async fn subscribe(&mut self, channel: Bytes) -> usize {
        let mut subscription_receiver = self.pub_sub_manager.subscribe(channel.clone()).await;

        let sender = self.sender.clone();

        let join_handle = tokio::spawn(async move {
            while subscription_receiver.changed().await.is_ok() {
                let _ = sender.send(subscription_receiver.borrow_and_update().clone());
            }
        });

        self.subscriptions.entry(channel).or_insert(join_handle);

        self.subscriptions.len()
    }

    pub async fn unsubscribe(&mut self, channel: Bytes) -> usize {
        if let Some(x) = self.subscriptions.remove(&channel) {
            x.abort()
        }

        self.subscriptions.len()
    }

    pub async fn publish(&self, channel: Bytes, message: RespType) -> usize {
        self.pub_sub_manager.publish(channel, message).await
    }

    pub fn in_subscribed_mode(&self) -> bool {
        !self.subscriptions.is_empty()
    }
}

impl Drop for PubSubClient {
    fn drop(&mut self) {
        self.subscriptions.values().for_each(JoinHandle::abort);
    }
}
