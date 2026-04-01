use std::{
    io::{Read, Write},
    net::TcpListener,
};

fn main() {
    let listener = TcpListener::bind("127.0.0.1:6379").unwrap();

    let mut input = Vec::new();

    for stream in listener.incoming() {
        match stream {
            Ok(mut _stream) => {
                let _ = _stream.read(&mut input).expect("Failed to read");
                _stream.write_all(b"+PONG\r\n").expect("Failed to write");
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
