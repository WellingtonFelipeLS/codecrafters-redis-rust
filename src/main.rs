use std::io;

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

use crate::resp_parser::{RespParser, RespType};

mod resp_parser;

fn resolve_command(prompt: &[&[u8]]) -> String {
    use RespType::*;

    let command = match prompt.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return RespParser::encode(&Null),
    };

    match command.as_slice() {
        b"echo" => prompt[1..]
            .iter()
            .map(|x| RespParser::encode(&BulkString(x)))
            .reduce(|acc, x| acc + &x)
            .unwrap_or(RespParser::encode(&BulkString(b""))),
        b"ping" => RespParser::encode(&SimpleString(b"PONG")),
        _ => RespParser::encode(&Null),
    }
}

async fn process_commands(mut stream: TcpStream) -> io::Result<()> {
    let mut input = [0u8; 1024];

    while let Ok(num_bytes_readed) = stream.read(&mut input).await
        && num_bytes_readed != 0
    {
        if let Some(decoded_prompt) = RespParser::simplified_decode(&input) {
            let response = resolve_command(&decoded_prompt);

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

    loop {
        match listener.accept().await {
            Ok((stream, _)) => {
                tokio::spawn(process_commands(stream));
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
