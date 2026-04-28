use std::{mem, sync::Arc};

use bytes::Bytes;
use tokio::sync::{OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock};

type CommandQueue = Vec<Vec<Bytes>>;
type PermissionToRun = OwnedRwLockReadGuard<()>;
type PermissionToExecute = OwnedRwLockWriteGuard<()>;

#[derive(Clone)]
pub struct TransactionRequestManager(Arc<RwLock<()>>);

impl TransactionRequestManager {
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

    pub async fn wait_permission(&mut self, trs: TransactionRequestManager) {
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
                TransactionRequestManager::upgrade_permission(permission).await;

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
