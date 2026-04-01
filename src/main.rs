use std::io;

use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn process_commands(mut stream: TcpStream) -> io::Result<()> {
    let mut input = [0u8; 20];

    while let Ok(num_bytes_readed) = stream.read(&mut input).await
        && num_bytes_readed != 0
    {
        stream.write_all(b"+PONG\r\n").await?;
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
