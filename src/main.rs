use std::{collections::HashMap, io, sync::Arc};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
};

use crate::resp_parser::{RespParser, RespType};

mod resp_parser;

async fn resolve_command(prompt: &[&[u8]], map: Arc<Mutex<HashMap<String, String>>>) -> String {
    use RespType::*;

    let command = match prompt.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return RespParser::encode(&Null),
    };

    match command.as_slice() {
        b"echo" => prompt[1..]
            .iter()
            .map(|x| RespParser::encode(&BulkString(Some(x))))
            .reduce(|acc, x| acc + &x)
            .unwrap_or(RespParser::encode(&BulkString(Some(b"")))),
        b"ping" => RespParser::encode(&SimpleString(b"PONG")),
        b"set" => {
            let key = match prompt.get(1) {
                Some(x) => x.iter().map(|&x| x as char).collect::<String>(),
                None => return RespParser::encode(&Null),
            };

            let value = match prompt.get(2) {
                Some(x) => x.iter().map(|&x| x as char).collect::<String>(),
                None => return RespParser::encode(&Null),
            };

            map.lock().await.insert(key, value);

            RespParser::encode(&SimpleString(b"OK"))
        }
        b"get" => {
            let key = match prompt.get(1) {
                Some(x) => x.iter().map(|&x| x as char).collect::<String>(),
                None => return RespParser::encode(&Null),
            };

            match map.lock().await.get(&key) {
                Some(value) => RespParser::encode(&BulkString(Some(value.as_bytes()))),
                None => RespParser::encode(&BulkString(None)),
            }
        }
        _ => RespParser::encode(&Null),
    }
}

async fn process_commands(
    mut stream: TcpStream,
    map: Arc<Mutex<HashMap<String, String>>>,
) -> io::Result<()> {
    let mut input = [0u8; 1024];

    while let Ok(num_bytes_readed) = stream.read(&mut input).await
        && num_bytes_readed != 0
    {
        if let Some(decoded_prompt) = RespParser::simplified_decode(&input) {
            let response = resolve_command(&decoded_prompt, map.clone()).await;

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
    let map = Arc::new(Mutex::new(HashMap::new()));

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(stream, map.clone()));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
