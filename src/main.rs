mod commands;
mod resp_parser;
mod utils;

use std::{collections::HashMap, io, sync::Arc};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

use crate::{
    commands::{echo, get, llen, lpop, lpush, lrange, ping, rpush, set},
    resp_parser::{RespParser, RespType},
    utils::{AsciiString, ListMap, VariableMap},
};

async fn resolve_command(prompt: &[&[u8]], variable_map: VariableMap, list_map: ListMap) -> String {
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
        b"echo" => echo(args),
        b"ping" => ping(),
        b"set" => set(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"get" => get(args, variable_map)
            .await
            .unwrap_or(RespParser::encode(&BulkString(None))),
        b"rpush" => rpush(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"lpush" => lpush(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Null)),
        b"lrange" => lrange(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Array(Some(Vec::new())))),
        b"llen" => llen(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&Integer(0))),
        b"lpop" => lpop(args, list_map)
            .await
            .unwrap_or(RespParser::encode(&BulkString(None))),
        _ => RespParser::encode(&Null),
    }
}

async fn process_commands(
    mut stream: TcpStream,
    variable_map: VariableMap,
    list_map: ListMap,
) -> io::Result<()> {
    let mut input = [0u8; 1024];

    while let Ok(num_bytes_readed) = stream.read(&mut input).await
        && num_bytes_readed != 0
    {
        if let Some(decoded_prompt) = RespParser::simplified_decode(&input) {
            let response =
                resolve_command(&decoded_prompt, variable_map.clone(), list_map.clone()).await;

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
    let variable_map = Arc::new(Mutex::new(HashMap::new()));
    let list_map = Arc::new(Mutex::new(HashMap::new()));

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(
                    stream,
                    variable_map.clone(),
                    list_map.clone(),
                ));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
