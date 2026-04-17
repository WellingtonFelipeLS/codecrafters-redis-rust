use std::{collections::LinkedList, time::Duration};

use bytes::{BufMut, Bytes, BytesMut};

use crate::utils::{ListMap, Transaction, Value, VariableMap, VariableType, get_i64, get_usize};
use crate::utils::{get_f64, i64_to_ascii_digit_bytes};
use crate::{
    resp_parser::RespType::{self, *},
    utils::ArcCondVarNotificator,
};

pub fn multi(prompt: &[Bytes], transaction: &mut Transaction) -> RespType {
    if transaction.is_open() {
        transaction.push(prompt.to_vec());
        SimpleString(Bytes::from_static(b"QUEUED"))
    } else {
        transaction.open();
        SimpleString(Bytes::from_static(b"OK"))
    }
}

pub fn echo(args: &[Bytes]) -> RespType {
    let mut result = args.iter().fold(BytesMut::new(), |mut acc, bytes| {
        acc.put_slice(bytes);
        acc.put_u8(b' ');
        acc
    });

    result.truncate(result.len() - 1);

    BulkString(result.freeze())
}

pub fn ping() -> RespType {
    SimpleString(Bytes::from_static(b"PONG"))
}

pub async fn type_command(args: &[Bytes], variable_map: VariableMap) -> Option<RespType> {
    let key = args.first()?;

    variable_map
        .read()
        .await
        .get(key)
        .map(Value::get_type_description)
        .map(SimpleString)
}

pub async fn set(args: &[Bytes], variable_map: VariableMap) -> Option<RespType> {
    let key = args.first()?;

    let value = args.get(1)?;

    let inner_value = match get_i64(value.clone()) {
        Some(integer) => VariableType::Integer(integer),
        None => VariableType::String(value.clone()),
    };

    let maybe_option = args.get(2).map(Bytes::as_ref);
    let maybe_arg_option = args.get(3).map(|x| get_usize(x.clone()));

    let value = match (maybe_option, maybe_arg_option) {
        (Some(b"EX"), Some(Some(x))) => {
            Value::with_expiration(inner_value, Duration::new(x as u64, 0))
        }
        (Some(b"PX"), Some(Some(x))) => {
            Value::with_expiration(inner_value, Duration::from_millis(x as u64))
        }
        _ => Value::new(inner_value),
    };

    variable_map.write().await.insert(key.clone(), value);

    SimpleString(Bytes::from_static(b"OK")).into()
}

pub async fn get(args: &[Bytes], variable_map: VariableMap) -> Option<RespType> {
    let key = args.first()?;

    let mut variable_map = variable_map.write().await;

    let value = variable_map.get(key)?;

    if value.is_expired() {
        variable_map.remove(key);

        None
    } else {
        let stringified = match value.value() {
            VariableType::String(string) => string.clone(),
            VariableType::Integer(integer) => i64_to_ascii_digit_bytes(*integer).into(),
        };

        BulkString(stringified).into()
    }
}

pub async fn rpush(
    args: &[Bytes],
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<RespType> {
    let list_name = args.first()?;

    let mut list_map = list_map.write().await;

    let list_len = match list_map.get_mut(list_name) {
        Some(list) => {
            list.extend(args[1..].iter().cloned());

            list.len()
        }
        None => {
            let list = args[1..].iter().cloned().collect::<LinkedList<_>>();

            let list_len = list.len();

            list_map.insert(list_name.clone(), list);

            list_len
        }
    };

    availability_condvar.notify(list_len);

    Integer(list_len as i64).into()
}

pub async fn lpush(
    args: &[Bytes],
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<RespType> {
    let list_name = args.first()?;

    let mut list_map = list_map.write().await;

    let list_len = match list_map.get_mut(list_name) {
        Some(list) => {
            args[1..].iter().cloned().for_each(|x| list.push_front(x));

            list.len()
        }
        None => {
            let list = args[1..].iter().rev().cloned().collect::<LinkedList<_>>();

            let list_len = list.len();

            list_map.insert(list_name.clone(), list);

            list_len
        }
    };

    availability_condvar.notify(list_len);

    Integer(list_len as i64).into()
}

pub async fn lrange(args: &[Bytes], list_map: ListMap) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map = list_map.read().await;

    let list = list_map.get(list_name)?;

    let len = list.len() as i64;

    let start = match args.get(1).cloned().map(get_i64)? {
        Some(x) if x.is_negative() => {
            let idx = len + x;
            if idx.is_negative() { 0 } else { idx }
        }
        Some(x) if x < len => x,
        _ => return None,
    } as usize;

    let stop = match args.get(2).cloned().map(get_i64)? {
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
        .cloned()
        .map(BulkString)
        .collect();

    Array(vec).into()
}

pub async fn llen(args: &[Bytes], list_map: ListMap) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map = list_map.read().await;

    let len = list_map.get(list_name)?.len() as i64;

    Integer(len).into()
}

pub async fn lpop(args: &[Bytes], list_map: ListMap) -> Option<RespType> {
    let list_name = args.first()?;

    let mut list_map = list_map.write().await;

    let list = list_map.get_mut(list_name)?;

    match args.get(1).cloned().map(get_usize) {
        Some(Some(num)) => {
            let num = num.min(list.len());

            (0..num)
                .try_fold(Vec::with_capacity(num), |mut acc, _| {
                    acc.push(list.pop_front()?);
                    Some(acc)
                })
                .map(|array| {
                    let resp_array = array.iter().cloned().map(BulkString).collect();

                    Array(resp_array)
                })
        }
        Some(None) => None,
        None => BulkString(list.pop_front()?).into(),
    }
}

pub async fn blpop(
    args: &[Bytes],
    list_map: ListMap,
    availability_condvar: ArcCondVarNotificator,
) -> Option<RespType> {
    let list_name = args.first()?;

    let timeout = args.get(1).cloned().and_then(get_f64)?;

    let mut list_map_guard = list_map.write().await;

    let the_list_does_not_exist_or_is_empty =
        !matches!(list_map_guard.get_mut(list_name), Some(list) if !list_name.is_empty());

    let mut list_map_guard = if the_list_does_not_exist_or_is_empty {
        if timeout == 0_f64 {
            availability_condvar
                .rw_write_wait(&list_map, list_map_guard)
                .await
        } else {
            tokio::time::timeout(
                Duration::from_secs_f64(timeout),
                availability_condvar.rw_write_wait(&list_map, list_map_guard),
            )
            .await
            .ok()?
        }
    } else {
        list_map_guard
    };

    let element = list_map_guard.get_mut(list_name)?.pop_front()?;

    Array(vec![BulkString(list_name.clone()), BulkString(element)]).into()
}

pub async fn incr(args: &[Bytes], variable_map: VariableMap) -> Option<RespType> {
    let key = args.first()?;

    let mut variable_map = variable_map.write().await;

    let value = variable_map
        .entry(key.clone())
        .and_modify(|value| {
            if value.is_expired() {
                *value = Value::new(VariableType::Integer(0));
            }
        })
        .or_insert(Value::new(VariableType::Integer(0)));

    match value.value_mut() {
        VariableType::String(_) => RespType::SimpleError(
            "ERR value is not an integer or out of range"
                .as_bytes()
                .into(),
        ),
        VariableType::Integer(integer) => {
            *integer += 1;
            RespType::Integer(*integer)
        }
    }
    .into()
}
