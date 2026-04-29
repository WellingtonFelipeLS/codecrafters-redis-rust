use std::sync::Arc;
use std::{collections::LinkedList, time::Duration};

use bytes::{BufMut, Bytes, BytesMut};

use crate::list_map::ListMap;
use crate::pub_sub::PubSubClient;
use crate::resp_parser::RespType::{self, *};
use crate::sorted_sets::SortedSets;
use crate::transaction::Transaction;
use crate::utils::{get_f64, i64_to_ascii_digit_bytes};
use crate::utils::{get_i64, get_usize};
use crate::variable_map::{Value, VariableMap, VariableType, WatchedVariables};

pub async fn resolve_command(
    prompt: &[Bytes],
    variable_map: Arc<VariableMap>,
    list_map: Arc<ListMap>,
    sorted_sets: Arc<SortedSets>,
    transaction: &mut Transaction,
    subscriptions: &mut PubSubClient,
    watched_variables: &mut WatchedVariables,
) -> RespType {
    use RespType::*;

    let command = match prompt.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return Null,
    };

    let args = &prompt[1..];

    if subscriptions.in_subscribed_mode() {
        resolve_command_in_subscribed_mode(&command, args, subscriptions).await
    } else {
        resolve_command_in_standard_mode(
            &command,
            args,
            prompt,
            variable_map,
            list_map,
            sorted_sets,
            transaction,
            subscriptions,
            watched_variables,
        )
        .await
    }
}

#[allow(clippy::too_many_arguments)]
async fn resolve_command_in_standard_mode(
    command: &[u8],
    args: &[Bytes],
    prompt: &[Bytes],
    variable_map: Arc<VariableMap>,
    list_map: Arc<ListMap>,
    sorted_sets: Arc<SortedSets>,
    transaction: &mut Transaction,
    pub_sub_client: &mut PubSubClient,
    watched_variables: &mut WatchedVariables,
) -> RespType {
    match command {
        b"exec" => {
            exec(
                variable_map,
                list_map,
                sorted_sets,
                transaction,
                pub_sub_client,
                watched_variables,
            )
            .await
        }
        b"multi" => multi(command, prompt, transaction),
        b"discard" => discard(transaction, watched_variables),
        _ if transaction.is_open() => multi(command, prompt, transaction),
        b"echo" => echo(args),
        b"ping" => ping_in_standard_mode(),
        b"type" => type_command(args, variable_map)
            .await
            .unwrap_or(SimpleString(Bytes::from_static(b"none"))),
        b"set" => set(args, variable_map).await.unwrap_or(Null),
        b"get" => get(args, variable_map).await.unwrap_or(NullBulkString),
        b"rpush" => rpush(args, list_map).await.unwrap_or(Null),
        b"lpush" => lpush(args, list_map).await.unwrap_or(Null),
        b"lrange" => lrange(args, list_map).await.unwrap_or(Array(Vec::new())),
        b"llen" => llen(args, list_map).await.unwrap_or(Integer(0)),
        b"lpop" => lpop(args, list_map).await.unwrap_or(NullBulkString),
        b"blpop" => blpop(args, list_map, transaction)
            .await
            .unwrap_or(NullArray),
        b"incr" => incr(args, variable_map).await.unwrap_or(Null),
        b"subscribe" => subscribe(args, pub_sub_client).await.unwrap_or(Null),
        b"publish" => publish(args, pub_sub_client).await.unwrap_or(Null),
        b"watch" => watch(args, variable_map, watched_variables).await,
        b"unwatch" => unwatch(watched_variables),
        b"acl" => acl(args).unwrap_or(NullBulkString),
        b"zadd" => zadd(args, sorted_sets).await.unwrap_or(Null),
        b"zrank" => zrank(args, sorted_sets).await.unwrap_or(NullBulkString),
        b"zrange" => zrange(args, sorted_sets).await.unwrap_or(Null),
        b"zcard" => zcard(args, sorted_sets).await.unwrap_or(Null),
        _ => Null,
    }
}

async fn resolve_command_in_subscribed_mode(
    command: &[u8],
    args: &[Bytes],
    pub_sub_client: &mut PubSubClient,
) -> RespType {
    match command {
        b"subscribe" => subscribe(args, pub_sub_client).await.unwrap_or(Null),
        b"unsubscribe" => unsubscribe(args, pub_sub_client).await.unwrap_or(Null),
        b"psubscribe" => SimpleString(Bytes::from_static(b"To be implemented...")),
        b"punsubscribe" => SimpleString(Bytes::from_static(b"To be implemented...")),
        b"ping" => ping_in_subscribed_mode(),
        b"quit" => SimpleString(Bytes::from_static(b"To be implemented...")),
        x => {
            let mut message = BytesMut::new();

            message.put_slice(b"ERR can't execute '");
            message.put(x);
            message.put_slice(b"': only (P|S)SUBSCRIBE / (P|S)UNSUBSCRIBE / PING / QUIT / RESET are allowed in this context");

            SimpleError(message.freeze())
        }
    }
}

async fn exec(
    variable_map: Arc<VariableMap>,
    list_map: Arc<ListMap>,
    sorted_sets: Arc<SortedSets>,
    transaction: &mut Transaction,
    subscriptions: &mut PubSubClient,
    watched_variables: &mut WatchedVariables,
) -> RespType {
    match transaction.start().await {
        Some(_) if watched_variables.has_changed() => {
            watched_variables.unwatch();
            transaction.close();
            NullArray
        }
        Some(command_queue) => {
            let mut result = Vec::new();

            for value in command_queue {
                let command_result = Box::pin(resolve_command(
                    &value,
                    variable_map.clone(),
                    list_map.clone(),
                    sorted_sets.clone(),
                    transaction,
                    subscriptions,
                    watched_variables,
                ))
                .await;

                result.push(command_result);
            }

            watched_variables.unwatch();

            transaction.close();

            Array(result)
        }
        None => SimpleError(Bytes::from_static(b"ERR EXEC without MULTI")),
    }
}

fn multi(command: &[u8], prompt: &[Bytes], transaction: &mut Transaction) -> RespType {
    if transaction.is_open() {
        match command {
            b"multi" => SimpleError(Bytes::from_static(b"ERR MULTI calls can not be nested")),
            b"watch" => SimpleError(Bytes::from_static(b"ERR WATCH inside MULTI is not allowed")),
            _ => {
                transaction.push(prompt.to_vec());
                SimpleString(Bytes::from_static(b"QUEUED"))
            }
        }
    } else {
        transaction.open();
        SimpleString(Bytes::from_static(b"OK"))
    }
}

fn discard(transaction: &mut Transaction, watched_variables: &mut WatchedVariables) -> RespType {
    if transaction.discard() {
        watched_variables.unwatch();
        SimpleString(Bytes::from_static(b"OK"))
    } else {
        SimpleError(Bytes::from_static(b"ERR DISCARD without MULTI"))
    }
}

fn echo(args: &[Bytes]) -> RespType {
    let mut result = args.iter().fold(BytesMut::new(), |mut acc, bytes| {
        acc.put_slice(bytes);
        acc.put_u8(b' ');
        acc
    });

    result.truncate(result.len() - 1);

    BulkString(result.freeze())
}

fn ping_in_standard_mode() -> RespType {
    SimpleString(Bytes::from_static(b"PONG"))
}

fn ping_in_subscribed_mode() -> RespType {
    Array(vec![
        BulkString(Bytes::from_static(b"pong")),
        BulkString(Bytes::new()),
    ])
}

async fn type_command(args: &[Bytes], variable_map: Arc<VariableMap>) -> Option<RespType> {
    let key = args.first()?;

    variable_map
        .read_lock()
        .await
        .get(key)
        .map(Value::get_type_description)
        .map(SimpleString)
}

async fn set(args: &[Bytes], variable_map: Arc<VariableMap>) -> Option<RespType> {
    let key = args.first()?.clone();

    let value = args.get(1)?;

    let inner_value = match get_i64(value.clone()) {
        Some(integer) => VariableType::Integer(integer),
        None => VariableType::String(value.clone()),
    };

    let maybe_option = args.get(2).map(Bytes::as_ref);
    let maybe_arg_option = args.get(3).map(|x| get_usize(x.clone()));

    match (maybe_option, maybe_arg_option) {
        (Some(b"EX"), Some(Some(x))) => {
            variable_map
                .insert_with_expiration(key, inner_value, Duration::new(x as u64, 0))
                .await
        }
        (Some(b"PX"), Some(Some(x))) => {
            variable_map
                .insert_with_expiration(key, inner_value, Duration::from_millis(x as u64))
                .await
        }
        _ => variable_map.insert(key, inner_value).await,
    }

    SimpleString(Bytes::from_static(b"OK")).into()
}

async fn get(args: &[Bytes], variable_map: Arc<VariableMap>) -> Option<RespType> {
    let key = args.first().cloned()?;

    let stringified = match variable_map.get_variable_type_if_not_expired(key).await? {
        VariableType::String(string) => string.clone(),
        VariableType::Integer(integer) => i64_to_ascii_digit_bytes(integer).into(),
    };

    BulkString(stringified).into()
}

async fn rpush(args: &[Bytes], list_map: Arc<ListMap>) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map_read_lock = list_map.list_read_lock().await;

    let iter = args[1..].iter().cloned();

    let list_len = match list_map_read_lock.get(list_name) {
        Some(list) => {
            let mut list = list.write().await;

            let prev_len = list.len();

            list.extend(iter);

            list_map.notify(list_name, list.len() - prev_len).await;

            list.len()
        }
        None => {
            let list = iter.collect::<LinkedList<_>>();

            let list_len = list.len();

            drop(list_map_read_lock);

            list_map.insert_list(list_name.clone(), list).await;

            list_map.notify(list_name, list_len).await;

            list_len
        }
    };

    Integer(list_len as i64).into()
}

async fn lpush(args: &[Bytes], list_map: Arc<ListMap>) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map_read_lock = list_map.list_read_lock().await;

    let list_len = match list_map_read_lock.get(list_name) {
        Some(list) => {
            let mut list = list.write().await;

            let prev_len = list.len();

            args[1..].iter().cloned().for_each(|x| list.push_front(x));

            list_map.notify(list_name, list.len() - prev_len).await;

            list.len()
        }
        None => {
            let list = args[1..].iter().rev().cloned().collect::<LinkedList<_>>();

            let list_len = list.len();

            drop(list_map_read_lock);

            list_map.insert_list(list_name.clone(), list).await;

            list_map.notify(list_name, list_len).await;

            list_len
        }
    };

    Integer(list_len as i64).into()
}

async fn lrange(args: &[Bytes], list_map: Arc<ListMap>) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map_read_lock = list_map.list_read_lock().await;

    let list = list_map_read_lock.get(list_name)?.read().await;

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

async fn llen(args: &[Bytes], list_map: Arc<ListMap>) -> Option<RespType> {
    let list_name = args.first()?;

    let len = list_map
        .list_read_lock()
        .await
        .get(list_name)?
        .read()
        .await
        .len() as i64;

    Integer(len).into()
}

async fn lpop(args: &[Bytes], list_map: Arc<ListMap>) -> Option<RespType> {
    let list_name = args.first()?;

    let list_map_read_lock = list_map.list_read_lock().await;

    let mut list = list_map_read_lock.get(list_name)?.write().await;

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

async fn blpop(
    args: &[Bytes],
    list_map: Arc<ListMap>,
    transaction: &mut Transaction,
) -> Option<RespType> {
    let list_name = args.first()?;

    let timeout = args.get(1).cloned().and_then(get_f64)?;

    list_map
        .insert_list(list_name.clone(), LinkedList::new())
        .await;

    let list_write_lock = list_map.list_read_lock().await.get(list_name).cloned()?;

    let list_write_guard = list_write_lock.write().await;

    let mut list_write_guard = if list_write_guard.is_empty() && !transaction.is_open() {
        if timeout == 0_f64 {
            list_map
                .subscribe(list_name, &list_write_lock, list_write_guard)
                .await?
        } else {
            list_map
                .subscribe_with_timeout(list_name, &list_write_lock, list_write_guard, timeout)
                .await?
        }
    } else {
        list_write_guard
    };

    let element = list_write_guard.pop_front()?;

    Array(vec![BulkString(list_name.clone()), BulkString(element)]).into()
}

async fn incr(args: &[Bytes], variable_map: Arc<VariableMap>) -> Option<RespType> {
    let key = args.first().cloned()?;

    match variable_map.increment_integer_value(key).await {
        VariableType::String(_) => RespType::SimpleError(Bytes::from_static(
            b"ERR value is not an integer or out of range",
        )),
        VariableType::Integer(integer) => RespType::Integer(integer),
    }
    .into()
}

async fn subscribe(args: &[Bytes], pub_sub_client: &mut PubSubClient) -> Option<RespType> {
    let channel = args.first().cloned()?;

    let number_of_subscriptions = pub_sub_client.subscribe(channel.clone()).await;

    Array(vec![
        BulkString(Bytes::from_static(b"subscribe")),
        BulkString(channel),
        Integer(number_of_subscriptions as i64),
    ])
    .into()
}

async fn unsubscribe(args: &[Bytes], pub_sub_client: &mut PubSubClient) -> Option<RespType> {
    let channel = args.first().cloned()?;

    let number_of_remaining_subscriptions = pub_sub_client.unsubscribe(channel.clone()).await;

    Array(vec![
        BulkString(Bytes::from_static(b"unsubscribe")),
        BulkString(channel),
        Integer(number_of_remaining_subscriptions as i64),
    ])
    .into()
}

async fn publish(args: &[Bytes], pub_sub_client: &mut PubSubClient) -> Option<RespType> {
    let (channel, message) = match args {
        [a, b] => (a.clone(), b.clone()),
        _ => return None,
    };

    let message = Array(vec![
        BulkString(Bytes::from_static(b"message")),
        BulkString(channel.clone()),
        BulkString(message),
    ]);

    let number_of_subscribers = pub_sub_client.publish(channel, message).await;

    Integer(number_of_subscribers as i64).into()
}

async fn watch(
    args: &[Bytes],
    variable_map: Arc<VariableMap>,
    watched_variables: &mut WatchedVariables,
) -> RespType {
    for key in args.iter().cloned() {
        variable_map.watch(key, watched_variables).await;
    }

    SimpleString(Bytes::from_static(b"OK"))
}

fn unwatch(watched_variables: &mut WatchedVariables) -> RespType {
    watched_variables.unwatch();

    SimpleString(Bytes::from_static(b"OK"))
}

async fn zadd(args: &[Bytes], sorted_sets: Arc<SortedSets>) -> Option<RespType> {
    let (name, score, member) = match args {
        [name, score, member] if let Some(score) = get_f64(score.clone()) => {
            (name.clone(), score, member.clone())
        }
        _ => return None,
    };

    let members_added = sorted_sets.insert(name, member, score).await;

    Integer(members_added as i64).into()
}

async fn zrank(args: &[Bytes], sorted_sets: Arc<SortedSets>) -> Option<RespType> {
    let (name, member) = match args {
        [name, member] => (name.clone(), member.clone()),
        _ => return None,
    };

    let idx = sorted_sets.index(name, member).await?;

    Integer(idx as i64).into()
}

async fn zrange(args: &[Bytes], sorted_sets: Arc<SortedSets>) -> Option<RespType> {
    let name = args.first().cloned()?;

    let start = args.get(1).cloned().and_then(get_i64)?;

    let stop = args.get(2).cloned().and_then(get_i64)?;

    let members = sorted_sets
        .range(name, start, stop)
        .await
        .into_iter()
        .map(BulkString)
        .collect();

    Array(members).into()
}

async fn zcard(args: &[Bytes], sorted_sets: Arc<SortedSets>) -> Option<RespType> {
    let name = args.first().cloned()?;

    let cardinality = sorted_sets.len(name).await;

    Integer(cardinality as i64).into()
}

fn acl(args: &[Bytes]) -> Option<RespType> {
    let command = match args.first() {
        Some(x) => x.to_ascii_lowercase(),
        None => return None,
    };

    match command.as_slice() {
        b"whoami" => BulkString(Bytes::from_static(b"default")).into(),
        b"getuser" => match args.get(1).map(Bytes::as_ref)? {
            b"default" => Array(vec![
                BulkString(Bytes::from_static(b"flags")),
                Array(vec![BulkString(Bytes::from_static(b"nopass"))]),
                BulkString(Bytes::from_static(b"passwords")),
                Array(Vec::new()),
            ])
            .into(),
            _ => None,
        },
        _ => None,
    }
}
