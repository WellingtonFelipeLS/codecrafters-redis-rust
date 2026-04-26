mod commands;
mod list_map;
mod resp_parser;
mod utils;

use std::{collections::HashMap, io, sync::Arc};

use bytes::BytesMut;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::RwLock,
};

use crate::{
    commands::resolve_command,
    list_map::ListMap,
    resp_parser::{RespParser, RespType},
    utils::{PubSubClient, PubSubManager, Transaction, TransactionRequestManager, VariableMap},
};

async fn process_commands(
    mut stream: TcpStream,
    variable_map: VariableMap,
    list_map: Arc<ListMap>,
    trs: TransactionRequestManager,
    mut pub_sub_client: PubSubClient,
) -> io::Result<()> {
    let mut input = BytesMut::with_capacity(1024);
    let mut transaction = Transaction::new();

    while let Ok(num_bytes_readed) = stream.read_buf(&mut input).await
        && num_bytes_readed != 0
    {
        transaction.wait_permission(trs.clone()).await;

        let response = if let Some(decoded_prompt) =
            RespParser::simplified_decode(input.split_to(num_bytes_readed).freeze())
        {
            resolve_command(
                &decoded_prompt,
                variable_map.clone(),
                list_map.clone(),
                &mut transaction,
                &mut pub_sub_client,
            )
            .await
        } else {
            RespType::Null
        };

        stream.write_all(&RespParser::encode(&response)).await?;

        input.reserve(1024);

        transaction.release_permission();
    }

    Ok(())
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:6379").await?;
    let variable_map = Arc::new(RwLock::new(HashMap::new()));
    let list_map = Arc::new(ListMap::new());
    let transaction_request_singleton = TransactionRequestManager::new();
    let pub_sub_manager = PubSubManager::new();

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(
                    stream,
                    variable_map.clone(),
                    list_map.clone(),
                    transaction_request_singleton.clone(),
                    pub_sub_manager.pub_sub_client_factory(),
                ));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
