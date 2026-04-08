use std::collections::LinkedList;
use std::time::Duration;

use crate::resp_parser::{
    RespParser,
    RespType::{self, *},
};
use crate::utils::{AsciiString, ListMap, Value, VariableMap};

pub fn echo(args: Vec<AsciiString>) -> String {
    args.iter()
        .map(AsciiString::to_string)
        .reduce(|acc, x| acc + " " + &x)
        .map(|x| RespParser::encode(&BulkString(x.as_bytes().into())))
        .unwrap_or(RespParser::encode(&BulkString(b"".as_ref().into())))
}

pub fn ping() -> String {
    RespParser::encode(&SimpleString(b"PONG".as_ref().into()))
}

pub async fn set<'a>(args: Vec<AsciiString<'a>>, variable_map: VariableMap) -> Option<String> {
    let key = args.first()?.to_string();

    let inner_value = args.get(1)?.to_string();

    let maybe_option = args.get(2).map(AsciiString::to_bytes);
    let maybe_arg_option = args.get(3).map(AsciiString::to_usize);

    let value = match (maybe_option, maybe_arg_option) {
        (Some(b"EX"), Some(Some(x))) => {
            Value::with_expiration(inner_value, Duration::new(x as u64, 0))
        }
        (Some(b"PX"), Some(Some(x))) => {
            Value::with_expiration(inner_value, Duration::from_millis(x as u64))
        }
        _ => Value::new(inner_value),
    };

    variable_map.lock().await.insert(key, value);

    RespParser::encode(&SimpleString(b"OK".as_ref().into())).into()
}

pub async fn get<'a>(args: Vec<AsciiString<'a>>, variable_map: VariableMap) -> Option<String> {
    let key = args.first()?.to_string();

    let mut variable_map = variable_map.lock().await;

    let value = variable_map.get(&key)?;

    if value.is_expired() {
        variable_map.remove(&key);

        None
    } else {
        RespParser::encode(&BulkString(value.as_bytes().into())).into()
    }
}

pub async fn rpush<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.lock().await;

    match list_map.get_mut(&list_name) {
        Some(list) => {
            list.extend(args[1..].iter().map(AsciiString::to_string));

            RespParser::encode(&Integer(list.len() as i64))
        }
        None => {
            let list = args[1..]
                .iter()
                .map(AsciiString::to_string)
                .collect::<LinkedList<_>>();

            let size = list.len() as i64;

            list_map.insert(list_name, list);

            RespParser::encode(&Integer(size))
        }
    }
    .into()
}

pub async fn lrange<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let list_map = list_map.lock().await;

    let list = list_map.get(&list_name)?;

    let len = list.len() as i64;

    let start = match args.get(1).map(AsciiString::to_i64)? {
        Some(x) if x.is_negative() => {
            let idx = len + x;
            if idx.is_negative() { 0 } else { idx }
        }
        Some(x) if x < len => x,
        _ => return None,
    } as usize;

    let stop = match args.get(2).map(AsciiString::to_i64)? {
        Some(x) if x.is_negative() => {
            let idx = len + x;
            if idx.is_negative() { 0 } else { idx }
        }
        Some(x) if x < len => x,
        Some(_) => len - 1,
        _ => return None,
    } as usize;

    if start > stop {
        return None;
    }

    let vec = list
        .iter()
        .skip(start)
        .take(stop - start + 1)
        .map(|x| BulkString(x.as_bytes().into()))
        .collect();

    RespParser::encode(&Array(vec)).into()
}

pub async fn lpush<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.lock().await;

    match list_map.get_mut(&list_name) {
        Some(list) => {
            args[1..]
                .iter()
                .map(AsciiString::to_string)
                .for_each(|x| list.push_front(x));

            RespParser::encode(&Integer(list.len() as i64))
        }
        None => {
            let list = args[1..]
                .iter()
                .rev()
                .map(AsciiString::to_string)
                .collect::<LinkedList<_>>();

            let size = list.len() as i64;

            list_map.insert(list_name, list);

            RespParser::encode(&Integer(size))
        }
    }
    .into()
}

pub async fn llen<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let list_map = list_map.lock().await;

    RespParser::encode(&Integer(list_map.get(&list_name)?.len() as i64)).into()
}

pub async fn lpop<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.lock().await;

    let list = list_map.get_mut(&list_name)?;

    match args.get(1).map(AsciiString::to_usize) {
        Some(Some(num)) => {
            let num = num.min(list.len());

            (0..num)
                .try_fold(Vec::with_capacity(num), |mut acc, _| {
                    acc.push(list.pop_front()?);
                    Some(acc)
                })
                .map(|array| {
                    let resp_array: Vec<RespType> = array
                        .iter()
                        .map(|string| BulkString(string.as_bytes().into()))
                        .collect();

                    RespParser::encode(&Array(resp_array.into()))
                })
        }
        Some(None) => None,
        None => RespParser::encode(&BulkString(list.pop_front()?.as_bytes().into())).into(),
    }
}
