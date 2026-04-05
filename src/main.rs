use std::{collections::HashMap, io, sync::Arc, time::Duration};

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex,
    time::Instant,
};

use crate::resp_parser::{RespParser, RespType};

mod resp_parser;

type Key = String;

struct Value {
    value: String,
    instant: Option<Instant>,
    duration: Option<Duration>,
}

impl Value {
    fn new(value: String) -> Self {
        Self {
            value,
            instant: None,
            duration: None,
        }
    }

    fn with_expiration(value: String, duration: Duration) -> Self {
        Self {
            value,
            instant: Some(Instant::now()),
            duration: Some(duration),
        }
    }

    fn is_expired(&self) -> bool {
        if let (Some(instant), Some(duration)) = (self.instant, self.duration) {
            instant.elapsed() >= duration
        } else {
            false
        }
    }

    fn as_bytes(&self) -> &[u8] {
        self.value.as_bytes()
    }
}

type Map = Arc<Mutex<HashMap<Key, Value>>>;

fn to_integer(array: &[u8]) -> Option<u64> {
    array.iter().try_fold(0, |acc, &x| {
        if !x.is_ascii_digit() {
            None
        } else {
            Some(acc * 10 + (x - b'0') as u64)
        }
    })
}

async fn resolve_command(prompt: &[&[u8]], map: Map) -> String {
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

            let inner_value = match prompt.get(2) {
                Some(x) => x.iter().map(|&x| x as char).collect::<String>(),
                None => return RespParser::encode(&Null),
            };

            let maybe_option = prompt.get(3);
            let maybe_arg_option = prompt.get(4).map(|x| to_integer(x));

            let value = match (maybe_option, maybe_arg_option) {
                (Some(&b"EX"), Some(Some(x))) => {
                    Value::with_expiration(inner_value, Duration::new(x, 0))
                }
                (Some(&b"PX"), Some(Some(x))) => {
                    Value::with_expiration(inner_value, Duration::from_millis(x))
                }
                _ => Value::new(inner_value),
            };

            map.lock().await.insert(key, value);

            RespParser::encode(&SimpleString(b"OK"))
        }
        b"get" => {
            let key = match prompt.get(1) {
                Some(x) => x.iter().map(|&x| x as char).collect::<String>(),
                None => return RespParser::encode(&Null),
            };

            let mut map = map.lock().await;

            match map.get(&key) {
                Some(value) => {
                    if value.is_expired() {
                        map.remove(&key);
                        RespParser::encode(&BulkString(None))
                    } else {
                        RespParser::encode(&BulkString(Some(value.as_bytes())))
                    }
                }
                None => RespParser::encode(&BulkString(None)),
            }
        }
        _ => RespParser::encode(&Null),
    }
}

async fn process_commands(mut stream: TcpStream, map: Map) -> io::Result<()> {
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
