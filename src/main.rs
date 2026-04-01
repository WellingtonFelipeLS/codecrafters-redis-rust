use std::{
    io::{Read, Write},
    net::TcpListener,
};

fn main() {
    let listener = TcpListener::bind("127.0.0.1:6379").unwrap();

    let mut input = [0u8; 20];

    for stream in listener.incoming() {
        match stream {
            Ok(mut _stream) => {
                while let Ok(num_bytes_readed) = _stream.read(&mut input)
                    && num_bytes_readed != 0
                {
                    _stream.write_all(b"+PONG\r\n").expect("Failed to write");
                }
            }
            Err(e) => {
                println!("error: {}", e);
            }
        }
    }
}
