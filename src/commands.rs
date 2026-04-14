use std::{collections::LinkedList, time::Duration};

use crate::utils::{AsciiString, ListMap, Transaction, Value, VariableMap, VariableType};
use crate::{
    resp_parser::{
        RespParser,
        RespType::{self, *},
    },
    utils::ArcCondVarNotificator,
};

pub fn multi(prompt: &[&[u8]], transaction: &mut Transaction) -> String {
    if transaction.is_open() {
        transaction.push(prompt.iter().map(|x| x.to_vec()).collect());
    } else {
        transaction.open();
    }

    RespParser::encode(&SimpleString("OK".as_bytes().into()))
}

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

pub async fn type_command<'a>(
    args: Vec<AsciiString<'a>>,
    variable_map: VariableMap,
) -> Option<String> {
    let key = args.first()?.to_string();

    variable_map
        .read()
        .await
        .get(&key)
        .map(|_| RespParser::encode(&SimpleString(b"string".as_ref().into())))
}

pub async fn set<'a>(args: Vec<AsciiString<'a>>, variable_map: VariableMap) -> Option<String> {
    let key = args.first()?.to_string();

    let stringified_value = args.get(1)?.to_string();

    let inner_value = match stringified_value.parse::<i64>() {
        Ok(integer) => VariableType::Integer(integer),
        Err(_) => VariableType::String(stringified_value),
    };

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

    variable_map.write().await.insert(key, value);

    RespParser::encode(&SimpleString(b"OK".as_ref().into())).into()
}

pub async fn get<'a>(args: Vec<AsciiString<'a>>, variable_map: VariableMap) -> Option<String> {
    let key = args.first()?.to_string();

    let mut variable_map = variable_map.write().await;

    let value = variable_map.get(&key)?;

    if value.is_expired() {
        variable_map.remove(&key);

        None
    } else {
        let stringified = match value.value() {
            VariableType::String(string) => string,
            VariableType::Integer(integer) => &integer.to_string(),
        };

        RespParser::encode(&BulkString(stringified.as_bytes().into())).into()
    }
}

pub async fn rpush<'a>(
    args: Vec<AsciiString<'a>>,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.write().await;

    let list_len = match list_map.get_mut(&list_name) {
        Some(list) => {
            list.extend(args[1..].iter().map(AsciiString::to_string));

            list.len()
        }
        None => {
            let list = args[1..]
                .iter()
                .map(AsciiString::to_string)
                .collect::<LinkedList<_>>();

            let list_len = list.len();

            list_map.insert(list_name, list);

            list_len
        }
    };

    availability_condvar.notify(list_len);

    RespParser::encode(&Integer(list_len as i64)).into()
}

pub async fn lpush<'a>(
    args: Vec<AsciiString<'a>>,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.write().await;

    let list_len = match list_map.get_mut(&list_name) {
        Some(list) => {
            args[1..]
                .iter()
                .map(AsciiString::to_string)
                .for_each(|x| list.push_front(x));

            list.len()
        }
        None => {
            let list = args[1..]
                .iter()
                .rev()
                .map(AsciiString::to_string)
                .collect::<LinkedList<_>>();

            let list_len = list.len();

            list_map.insert(list_name, list);

            list_len
        }
    };

    availability_condvar.notify(list_len);

    RespParser::encode(&Integer(list_len as i64)).into()
}

pub async fn lrange<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let list_map = list_map.read().await;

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

pub async fn llen<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let list_map = list_map.read().await;

    RespParser::encode(&Integer(list_map.get(&list_name)?.len() as i64)).into()
}

pub async fn lpop<'a>(args: Vec<AsciiString<'a>>, list_map: ListMap) -> Option<String> {
    let list_name = args.first()?.to_string();

    let mut list_map = list_map.write().await;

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

                    RespParser::encode(&Array(resp_array))
                })
        }
        Some(None) => None,
        None => RespParser::encode(&BulkString(list.pop_front()?.as_bytes().into())).into(),
    }
}

pub async fn blpop<'a>(
    args: Vec<AsciiString<'a>>,
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<String> {
    let list_name = args.first()?.to_string();

    let timeout = args.get(1)?.to_f32()?;

    let mut list_map_guard = list_map.write().await;

    let the_list_does_not_exist_or_is_empty =
        !matches!(list_map_guard.get_mut(&list_name), Some(list) if !list_name.is_empty());

    let mut list_map_guard = if the_list_does_not_exist_or_is_empty {
        if timeout == 0_f32 {
            availability_condvar
                .rw_write_wait(&list_map, list_map_guard)
                .await
        } else {
            tokio::time::timeout(
                Duration::from_secs_f32(timeout),
                availability_condvar.rw_write_wait(&list_map, list_map_guard),
            )
            .await
            .ok()?
        }
    } else {
        list_map_guard
    };

    let element = list_map_guard.get_mut(&list_name)?.pop_front()?;

    RespParser::encode(&Array(vec![
        BulkString(list_name.as_bytes().into()),
        BulkString(element.as_bytes().into()),
    ]))
    .into()
}

pub async fn incr<'a>(args: Vec<AsciiString<'a>>, variable_map: VariableMap) -> Option<String> {
    let key = args.first()?.to_string();

    let mut variable_map = variable_map.write().await;

    let value = variable_map
        .entry(key)
        .and_modify(|value| {
            if value.is_expired() {
                *value = Value::new(VariableType::Integer(0));
            }
        })
        .or_insert(Value::new(VariableType::Integer(0)));

    let resp_type = match value.value_mut() {
        VariableType::String(_) => RespType::SimpleError(
            "ERR value is not an integer or out of range"
                .as_bytes()
                .into(),
        ),
        VariableType::Integer(integer) => {
            *integer += 1;
            RespType::Integer(*integer)
        }
    };

    RespParser::encode(&resp_type).into()
}
