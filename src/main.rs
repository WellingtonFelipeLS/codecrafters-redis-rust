mod commands;
mod list_map;
mod pub_sub;
mod resp_parser;
mod sorted_sets;
mod transaction;
mod utils;
mod variable_map;

use std::{io, sync::Arc};

use bytes::BytesMut;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

use crate::{
    commands::resolve_command,
    list_map::ListMap,
    pub_sub::PubSubServer,
    resp_parser::{RespParser, RespType},
    sorted_sets::SortedSets,
    transaction::{Transaction, TransactionRequestManager},
    variable_map::{VariableMap, WatchedVariables},
};

async fn process_commands(
    stream: TcpStream,
    variable_map: Arc<VariableMap>,
    list_map: Arc<ListMap>,
    trs: TransactionRequestManager,
    pub_sub_server: PubSubServer,
    sorted_set: Arc<SortedSets>,
) -> io::Result<()> {
    let mut input = BytesMut::with_capacity(1024);
    let mut transaction = Transaction::new();
    let mut watched_variables = WatchedVariables::new();

    let (mut reader, mut writer) = stream.into_split();
    let (tx, mut rx) = mpsc::unbounded_channel::<RespType>();

    tokio::spawn(async move {
        while let Some(message) = rx.recv().await {
            let _ = writer.write_all(&RespParser::encode(&message)).await;
        }
    });

    let mut pub_sub_client = pub_sub_server.pub_sub_client_factory(tx.clone());

    while let Ok(num_bytes_readed) = reader.read_buf(&mut input).await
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
                sorted_set.clone(),
                &mut transaction,
                &mut pub_sub_client,
                &mut watched_variables,
            )
            .await
        } else {
            RespType::Null
        };

        let _ = tx.send(response);

        input.reserve(1024);

        transaction.release_permission();
    }

    Ok(())
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:6379").await?;
    let variable_map = Arc::new(VariableMap::new());
    let list_map = Arc::new(ListMap::new());
    let transaction_request_singleton = TransactionRequestManager::new();
    let pub_sub_manager = PubSubServer::new();
    let sorted_set = Arc::new(SortedSets::new());

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(
                    stream,
                    variable_map.clone(),
                    list_map.clone(),
                    transaction_request_singleton.clone(),
                    pub_sub_manager.clone(),
                    sorted_set.clone(),
                ));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
