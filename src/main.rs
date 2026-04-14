mod commands;
mod resp_parser;
mod utils;

use std::{collections::HashMap, io, sync::Arc};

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
    utils::{
        ArcCondVarNotificator, AsciiString, CondVarNotificator, ListMap, Transaction, VariableMap,
    },
};

async fn resolve_command(
    prompt: &[&[u8]],
    variable_map: VariableMap,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
    transaction: &mut Transaction,
) -> String {
    use RespType::*;

    let command = match prompt.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return RespParser::encode(&Null),
    };

    let args = prompt[1..]
        .iter()
        .cloned()
        .map(AsciiString::from)
        .collect::<Vec<_>>();

    match command.as_slice() {
        b"multi" => multi(prompt, transaction),
        b"echo" => echo(args),
        b"ping" => ping(),
        b"type" => type_command(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&SimpleString(b"none".as_ref().into()))),
        b"set" => set(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"get" => get(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&NullBulkString)),
        b"rpush" => rpush(args, list_map, availability_condvar)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"lpush" => lpush(args, list_map, availability_condvar)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"lrange" => lrange(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Array(Vec::new()))),
        b"llen" => llen(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Integer(0))),
        b"lpop" => lpop(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&NullBulkString)),
        b"blpop" => blpop(args, list_map, availability_condvar)
            .await
            .unwrap_or(RespParser::encode(&NullArray)),
        b"incr" => incr(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        _ => RespParser::encode(&Null),
    }
}

async fn process_commands(
    mut stream: TcpStream,
    variable_map: VariableMap,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> io::Result<()> {
    let mut input = [0u8; 1024];
    let mut transaction = Transaction::new();

    while let Ok(num_bytes_readed) = stream.read(&mut input).await
        && num_bytes_readed != 0
    {
        if let Some(decoded_prompt) = RespParser::simplified_decode(&input) {
            let response = resolve_command(
                &decoded_prompt,
                variable_map.clone(),
                list_map.clone(),
                availability_condvar.clone(),
                &mut transaction,
            )
            .await;

            stream.write_all(response.as_bytes()).await?;
        } else {
            stream
                .write_all(RespParser::encode(&RespType::Null).as_bytes())
                .await?;
        }

        input.fill(0);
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
