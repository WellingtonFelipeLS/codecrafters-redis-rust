mod commands;
mod resp_parser;
mod utils;

use std::{collections::HashMap, io, sync::Arc};

use bytes::{Bytes, BytesMut};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::RwLock,
};

use crate::{
    commands::{
        blpop, echo, get, incr, llen, lpop, lpush, lrange, multi, ping, rpush, set, type_command,
    },
    resp_parser::{RespParser, RespType},
    utils::{ArcCondVarNotificator, CondVarNotificator, ListMap, Transaction, VariableMap},
};

async fn resolve_command(
    prompt: &[Bytes],
    variable_map: VariableMap,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
    transaction: &mut Transaction,
) -> Bytes {
    use RespType::*;

    let command = match prompt.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return RespParser::encode(&Null),
    };

    let args = &prompt[1..];

    let response = match command.as_slice() {
        b"exec" => {
            if transaction.is_open() {
                transaction.close();
                Array(Vec::new())
            } else {
                SimpleError(Bytes::from_static(b"ERR EXEC without MULTI"))
            }
        }
        b"multi" => multi(prompt, transaction),
        _ if transaction.is_open() => multi(prompt, transaction),
        b"echo" => echo(args),
        b"ping" => ping(),
        b"type" => type_command(args, variable_map)
            .await
            .unwrap_or(SimpleString(Bytes::from_static(b"none"))),
        b"set" => set(args, variable_map).await.unwrap_or(Null),
        b"get" => get(args, variable_map).await.unwrap_or(NullBulkString),
        b"rpush" => rpush(args, list_map, availability_condvar)
            .await
            .unwrap_or(Null),
        b"lpush" => lpush(args, list_map, availability_condvar)
            .await
            .unwrap_or(Null),
        b"lrange" => lrange(args, list_map).await.unwrap_or(Array(Vec::new())),
        b"llen" => llen(args, list_map).await.unwrap_or(Integer(0)),
        b"lpop" => lpop(args, list_map).await.unwrap_or(NullBulkString),
        b"blpop" => blpop(args, list_map, availability_condvar)
            .await
            .unwrap_or(NullArray),
        b"incr" => incr(args, variable_map).await.unwrap_or(Null),
        _ => Null,
    };

    RespParser::encode(&response)
}

async fn process_commands(
    mut stream: TcpStream,
    variable_map: VariableMap,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> io::Result<()> {
    let mut input = BytesMut::with_capacity(1024);
    let mut transaction = Transaction::new();

    while let Ok(num_bytes_readed) = stream.read_buf(&mut input).await
        && num_bytes_readed != 0
    {
        if let Some(decoded_prompt) =
            RespParser::simplified_decode(input.split_to(num_bytes_readed).freeze())
        {
            let response = resolve_command(
                &decoded_prompt,
                variable_map.clone(),
                list_map.clone(),
                availability_condvar.clone(),
                &mut transaction,
            )
            .await;

            stream.write_all(&response).await?;
        } else {
            stream
                .write_all(&RespParser::encode(&RespType::Null))
                .await?;
        }

        input.reserve(1024);
    }

    Ok(())
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let listener = TcpListener::bind("127.0.0.1:6379").await?;
    let variable_map = Arc::new(RwLock::new(HashMap::new()));
    let list_map = Arc::new(RwLock::new(HashMap::new()));
    let availability_condvar = Arc::new(CondVarNotificator::new());

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(
                    stream,
                    variable_map.clone(),
                    list_map.clone(),
                    availability_condvar.clone(),
                ));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
