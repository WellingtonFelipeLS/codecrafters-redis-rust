use std::collections::{BTreeMap, BTreeSet};

use num_bigint::{BigInt, Sign};
use ordered_float::OrderedFloat;

use crate::utils::AsciiString;

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum RespType<'a> {
    SimpleString(AsciiString<'a>),
    SimpleError(AsciiString<'a>),
    Integer(i64),
    BulkString(Option<AsciiString<'a>>),
    Array(Option<Vec<Self>>),
    Null,
    Boolean(bool),
    Double(OrderedFloat<f64>),
    BigNumber(BigInt),
    BulkError(AsciiString<'a>),
    Map(BTreeMap<Self, Self>),
    Attribute(Box<Self>, BTreeMap<Self, Self>),
    Set(BTreeSet<Self>),
    Push(Vec<Self>),
}

pub struct RespParser;

impl RespParser {
    pub fn encode(message: &RespType) -> String {
        use RespType::*;

        match message {
            SimpleString(string) => {
                format!("+{string}\r\n",)
            }
            SimpleError(simple_error) => {
                format!("-{simple_error}\r\n",)
            }
            Integer(integer) => {
                format!(":{integer}\r\n",)
            }
            BulkString(bulk_string) => match bulk_string {
                Some(x) => format!("${}\r\n{x}\r\n", x.len()),
                None => "$-1\r\n".into(),
            },
            Array(array) => match array {
                Some(x) => format!("*{}\r\n{}", x.len(), Self::print_iter(x, Self::encode)),
                None => "*-1\r\n".into(),
            },
            Null => "_\r\n".to_string(),
            Boolean(boolean) => {
                format!("#{}\r\n", if *boolean { 't' } else { 'f' })
            }
            Double(ordered_float) => {
                format!(",{ordered_float}\r\n")
            }
            BigNumber(big_int) => {
                format!("({big_int}\r\n")
            }
            BulkError(bulk_error) => {
                format!("!{}\r\n{bulk_error}\r\n", bulk_error.len(),)
            }
            Map(map) => {
                format!(
                    "%{}\r\n{}",
                    map.len(),
                    Self::print_iter(map, |(k, v)| Self::encode(k) + &Self::encode(v))
                )
            }
            Attribute(data, attibute) => {
                format!(
                    "|{}\r\n{}{}",
                    attibute.len(),
                    Self::print_iter(attibute, |(k, v)| Self::encode(k) + &Self::encode(v)),
                    Self::encode(data)
                )
            }
            Set(set) => {
                format!("~{}\r\n{}", set.len(), Self::print_iter(set, Self::encode))
            }
            Push(data) => {
                format!(
                    ">{}\r\n{}",
                    data.len(),
                    Self::print_iter(data, Self::encode)
                )
            }
        }
    }

    pub fn simplified_decode(resp: &[u8]) -> Option<Vec<&[u8]>> {
        if resp[0] != b'*' {
            return None;
        }

        let first_crlf_pos = Self::find_crfl_position(resp)?;

        let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
            .parse::<i64>()
            .ok()?;

        if number_of_elements.is_negative() {
            return None;
        }

        let mut array = Vec::with_capacity(number_of_elements as usize);

        let mut length_begin = first_crlf_pos + 3;
        let mut element_begin_idx;

        for _ in 0..number_of_elements {
            let next_crlf = Self::find_crfl_position(&resp[length_begin..])?;

            let length = resp[length_begin..length_begin + next_crlf]
                .iter()
                .map(|&x| x as char)
                .collect::<String>()
                .parse::<i64>()
                .ok()?;

            if length.is_positive() {
                element_begin_idx = length_begin + next_crlf + 2;
                let element = &resp[element_begin_idx..element_begin_idx + length as usize];

                array.push(element);

                length_begin = element_begin_idx + length as usize + 3;
            }
        }

        Some(array)
    }

    #[allow(unused)]
    pub fn decode<'a>(resp: &'a [u8]) -> Option<RespType<'a>> {
        Self::decode_aux(resp).map(|x| x.0)
    }

    #[allow(unused)]
    fn decode_aux<'a>(resp: &'a [u8]) -> Option<(RespType<'a>, usize)> {
        use RespType::*;

        match resp.first()? {
            b'+' => {
                let crlf_position = Self::find_crfl_position(resp)?;

                Some((
                    SimpleString(resp[1..crlf_position].into()),
                    crlf_position + 2,
                ))
            }
            b'-' => {
                let crlf_position = Self::find_crfl_position(resp)?;
                Some((
                    SimpleError(resp[1..crlf_position].into()),
                    crlf_position + 2,
                ))
            }
            b':' => {
                let crlf_position = Self::find_crfl_position(resp)?;

                let integer = resp[1..crlf_position]
                    .iter()
                    .map(|&x| x as char)
                    .collect::<String>()
                    .parse::<i64>()
                    .ok()?;

                Some((Integer(integer), crlf_position + 2))
            }
            b'$' | b'=' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let length = resp[1..first_crlf_pos]
                    .iter()
                    .map(|&x| x as char)
                    .collect::<String>()
                    .parse::<i64>()
                    .ok()?;

                if length.is_negative() {
                    return Some((BulkString(None), first_crlf_pos + 2));
                }

                let final_idx = first_crlf_pos + length as usize + 2;

                let data = &resp[first_crlf_pos + 2..final_idx];

                Some((BulkString(Some(data.into())), final_idx + 2))
            }
            b'*' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
                    .parse::<i64>()
                    .ok()?;

                if number_of_elements.is_negative() {
                    return Some((Array(None), first_crlf_pos + 2));
                }

                let mut array = Vec::with_capacity(number_of_elements as usize);

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(&resp[element_begin_idx..])?;

                    array.push(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Array(Some(array)), element_begin_idx))
            }
            b'_' => Some((Null, 3)),
            b'#' => Some((Boolean(resp[1] == b't'), 4)),
            b',' => {
                let crlf_pos = Self::find_crfl_position(resp)?;

                let double = match &resp[1..crlf_pos] {
                    b"inf" => f64::INFINITY,
                    b"-inf" => f64::NEG_INFINITY,
                    b"nan" => f64::NAN,
                    x => Self::get_value(x).parse::<f64>().ok()?,
                };

                Some((Double(OrderedFloat(double)), crlf_pos + 2))
            }
            b'(' => {
                let crlf_pos = Self::find_crfl_position(resp)?;

                let sign = match resp[1] {
                    b'-' => Sign::Minus,
                    _ => Sign::Plus,
                };

                let big_number =
                    BigInt::new(sign, resp[1..crlf_pos].iter().map(|&x| x as u32).collect());

                Some((BigNumber(big_number), crlf_pos + 2))
            }
            b'!' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let length = resp[1..first_crlf_pos]
                    .iter()
                    .map(|&x| x as char)
                    .collect::<String>()
                    .parse::<i64>()
                    .ok()?;

                if length.is_negative() {
                    return Some((Null, first_crlf_pos + 2));
                }

                let final_idx = first_crlf_pos + length as usize + 2;

                let data = &resp[first_crlf_pos + 2..final_idx];

                Some((BulkError(data.into()), final_idx + 2))
            }
            b'%' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
                    .parse::<usize>()
                    .ok()?;

                let mut map = BTreeMap::new();

                let mut key_begin_idx = first_crlf_pos + 2;

                let mut value_begin_idx;

                for _ in 0..number_of_elements {
                    let (key, associated_value_begin_idx) =
                        Self::decode_aux(&resp[key_begin_idx..])?;

                    value_begin_idx = key_begin_idx + associated_value_begin_idx;

                    println!("value_begin_idx: {value_begin_idx}");

                    let (value, next_key_begin_idx) = Self::decode_aux(&resp[value_begin_idx..])?;

                    map.insert(key, value);

                    key_begin_idx = value_begin_idx + next_key_begin_idx;
                }

                Some((Map(map), key_begin_idx))
            }
            b'|' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
                    .parse::<usize>()
                    .ok()?;

                let mut attribute = BTreeMap::new();

                let mut key_begin_idx = first_crlf_pos + 2;

                let mut value_begin_idx;

                for _ in 0..number_of_elements {
                    let (key, associated_value_begin_idx) =
                        Self::decode_aux(&resp[key_begin_idx..])?;

                    value_begin_idx = key_begin_idx + associated_value_begin_idx;

                    let (value, next_key_begin_idx) = Self::decode_aux(&resp[value_begin_idx..])?;

                    attribute.insert(key, value);

                    key_begin_idx = value_begin_idx + next_key_begin_idx;
                }

                let (data, next_idx) = Self::decode_aux(&resp[key_begin_idx..])?;

                Some((Attribute(Box::new(data), attribute), next_idx))
            }
            b'~' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
                    .parse::<usize>()
                    .ok()?;

                let mut set = BTreeSet::new();

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(&resp[element_begin_idx..])?;

                    set.insert(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Set(set), element_begin_idx))
            }
            b'>' => {
                let first_crlf_pos = Self::find_crfl_position(resp)?;

                let number_of_elements = Self::get_value(&resp[1..first_crlf_pos])
                    .parse::<usize>()
                    .ok()?;

                let mut array = Vec::with_capacity(number_of_elements);

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(&resp[element_begin_idx..])?;

                    array.push(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Push(array), element_begin_idx))
            }
            _ => None,
        }
    }

    fn get_value(slice: &[u8]) -> String {
        slice.iter().map(|&x| x as char).collect::<String>()
    }

    fn find_crfl_position(slice: &[u8]) -> Option<usize> {
        slice.windows(2).position(|x| x == b"\r\n")
    }

    fn print_iter<I, F>(collection: I, f: F) -> String
    where
        I: IntoIterator,
        F: FnMut(I::Item) -> String,
    {
        collection
            .into_iter()
            .map(f)
            .fold(String::new(), |acc, x| acc + &x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RespType::*;

    #[test]
    fn test_decode_simple_string() {
        let simple_string = b"+OK\r\n";
        let decoded = RespParser::decode(simple_string);

        assert_eq!(decoded, Some(SimpleString(b"OK".as_ref().into())));
    }

    #[test]
    fn test_encode_simple_string() {
        let simple_string = SimpleString(b"OK".as_ref().into());
        let encoded = RespParser::encode(&simple_string);

        assert_eq!(encoded, "+OK\r\n");
    }

    #[test]
    fn test_decode_simple_error() {
        let simple_error = b"-Error message\r\n";
        let decoded = RespParser::decode(simple_error);

        assert_eq!(decoded, Some(SimpleError(b"Error message".as_ref().into())));
    }

    #[test]
    fn test_encode_simple_error() {
        let simple_error = SimpleError(b"Error message".as_ref().into());
        let encoded = RespParser::encode(&simple_error);

        assert_eq!(encoded, "-Error message\r\n");
    }

    #[test]
    fn test_decode_integer() {
        let integer = b":1000\r\n";
        let decoded = RespParser::decode(integer);

        assert_eq!(decoded, Some(Integer(1000)));
    }

    #[test]
    fn test_encode_integer() {
        let integer = Integer(1000);
        let encoded = RespParser::encode(&integer);

        assert_eq!(encoded, ":1000\r\n");
    }

    #[test]
    fn test_decode_empty_bulk_string() {
        let empty_bulk_string = b"$0\r\n\r\n";
        let decoded = RespParser::decode(empty_bulk_string);

        assert_eq!(decoded, Some(BulkString(Some(b"".as_ref().into()))));
    }

    #[test]
    fn test_encode_empty_bulk_string() {
        let empty_bulk_string = BulkString(Some(b"".as_ref().into()));
        let encoded = RespParser::encode(&empty_bulk_string);

        assert_eq!(encoded, "$0\r\n\r\n");
    }

    #[test]
    fn test_decode_bulk_string() {
        let bulk_string = b"$5\r\nhello\r\n";
        let decoded = RespParser::decode(bulk_string);

        assert_eq!(decoded, Some(BulkString(Some(b"hello".as_ref().into()))));
    }

    #[test]
    fn test_encode_bulk_string() {
        let bulk_string = BulkString(Some(b"hello".as_ref().into()));
        let encoded = RespParser::encode(&bulk_string);

        assert_eq!(encoded, "$5\r\nhello\r\n");
    }

    #[test]
    fn test_decode_empty_array() {
        let empty_array = b"*0\r\n";
        let decoded = RespParser::decode(empty_array);

        assert_eq!(decoded, Some(Array(Some(Vec::new()))));
    }

    #[test]
    fn test_encode_empty_array() {
        let empty_array = Array(Some(Vec::new()));
        let encoded = RespParser::encode(&empty_array);

        assert_eq!(encoded, "*0\r\n");
    }

    #[test]
    fn test_decode_array() {
        let array = b"*2\r\n$5\r\nhello\r\n$5\r\nworld\r\n";
        let decoded = RespParser::decode(array);

        assert_eq!(
            decoded,
            Some(Array(Some(vec![
                BulkString(Some(b"hello".as_ref().into())),
                BulkString(Some(b"world".as_ref().into()))
            ])))
        );
    }

    #[test]
    fn test_encode_array() {
        let array = Array(Some(vec![
            BulkString(Some(b"hello".as_ref().into())),
            BulkString(Some(b"world".as_ref().into())),
        ]));
        let encoded = RespParser::encode(&array);

        assert_eq!(encoded, "*2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
    }

    #[test]
    fn test_decode_null() {
        let null = b"_\r\n";
        let decoded = RespParser::decode(null);

        assert_eq!(decoded, Some(Null));
    }

    #[test]
    fn test_encode_null() {
        let null = Null;
        let encoded = RespParser::encode(&null);

        assert_eq!(encoded, "_\r\n");
    }

    #[test]
    fn test_decode_boolean() {
        let boolean = b"#t\r\n";
        let decoded = RespParser::decode(boolean);

        assert_eq!(decoded, Some(Boolean(true)));
    }

    #[test]
    fn test_encode_boolean() {
        let boolean = Boolean(true);
        let encoded = RespParser::encode(&boolean);

        assert_eq!(encoded, "#t\r\n");
    }

    #[test]
    fn test_decode_double() {
        let double = b",1.23\r\n";
        let decoded = RespParser::decode(double);

        assert_eq!(decoded, Some(Double(1.23.into())));
    }

    #[test]
    fn test_encode_double() {
        let double = Double(1.23.into());
        let encoded = RespParser::encode(&double);

        assert_eq!(encoded, ",1.23\r\n");
    }

    #[test]
    fn test_decode_empty_bulk_error() {
        let empty_bulk_error = b"!0\r\n\r\n";
        let decoded = RespParser::decode(empty_bulk_error);

        assert_eq!(decoded, Some(BulkError(b"".as_ref().into())));
    }

    #[test]
    fn test_encode_empty_bulk_error() {
        let empty_bulk_error = BulkError(b"".as_ref().into());
        let encoded = RespParser::encode(&empty_bulk_error);

        assert_eq!(encoded, "!0\r\n\r\n");
    }

    #[test]
    fn test_decode_bulk_error() {
        let bulk_error = b"!21\r\nSYNTAX invalid syntax\r\n";
        let decoded = RespParser::decode(bulk_error);

        assert_eq!(
            decoded,
            Some(BulkError(b"SYNTAX invalid syntax".as_ref().into()))
        );
    }

    #[test]
    fn test_encode_bulk_error() {
        let bulk_error = BulkError(b"SYNTAX invalid syntax".as_ref().into());
        let encoded = RespParser::encode(&bulk_error);

        assert_eq!(encoded, "!21\r\nSYNTAX invalid syntax\r\n");
    }

    #[test]
    fn test_decode_map() {
        let map = b"%2\r\n+first\r\n:1\r\n+second\r\n:2\r\n";
        let decoded = RespParser::decode(map);

        assert_eq!(
            decoded,
            Some(Map(BTreeMap::from([
                (SimpleString(b"first".as_ref().into()), Integer(1)),
                (SimpleString(b"second".as_ref().into()), Integer(2))
            ])))
        );
    }

    #[test]
    fn test_encode_map() {
        let map = Map(BTreeMap::from([
            (SimpleString(b"first".as_ref().into()), Integer(1)),
            (SimpleString(b"second".as_ref().into()), Integer(2)),
        ]));
        let encoded = RespParser::encode(&map);

        assert_eq!(encoded, "%2\r\n+first\r\n:1\r\n+second\r\n:2\r\n");
    }

    #[test]
    fn test_decode_map_with_collection() {
        let map = b"%1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n";
        let decoded = RespParser::decode(map);

        assert_eq!(
            decoded,
            Some(Map(BTreeMap::from([(
                SimpleString(b"key-popularity".as_ref().into()),
                Map(BTreeMap::from([
                    (
                        BulkString(Some(b"a".as_ref().into())),
                        Double(0.1923.into())
                    ),
                    (
                        BulkString(Some(b"b".as_ref().into())),
                        Double(0.0012.into())
                    ),
                ])),
            )])))
        )
    }

    #[test]
    fn test_encode_map_with_collection() {
        let map = Map(BTreeMap::from([(
            SimpleString(b"key-popularity".as_ref().into()),
            Map(BTreeMap::from([
                (
                    BulkString(Some(b"a".as_ref().into())),
                    Double(0.1923.into()),
                ),
                (
                    BulkString(Some(b"b".as_ref().into())),
                    Double(0.0012.into()),
                ),
            ])),
        )]));
        let encoded = RespParser::encode(&map);

        assert_eq!(
            encoded,
            "%1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n"
        );
    }

    #[test]
    fn test_decode_attribute() {
        let attribute = b"|1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n*2\r\n:2039123\r\n:9543892\r\n";
        let decoded = RespParser::decode(attribute);

        assert_eq!(
            decoded,
            Some(Attribute(
                Array(Some(vec![Integer(2039123), Integer(9543892)])).into(),
                BTreeMap::from([(
                    SimpleString(b"key-popularity".as_ref().into()),
                    Map(BTreeMap::from([
                        (
                            BulkString(Some(b"a".as_ref().into())),
                            Double(0.1923.into())
                        ),
                        (
                            BulkString(Some(b"b".as_ref().into())),
                            Double(0.0012.into())
                        )
                    ]))
                )])
            ))
        );
    }

    #[test]
    fn test_encode_attribute() {
        let attribute = Attribute(
            Array(Some(vec![Integer(2039123), Integer(9543892)])).into(),
            BTreeMap::from([(
                SimpleString(b"key-popularity".as_ref().into()),
                Map(BTreeMap::from([
                    (
                        BulkString(Some(b"a".as_ref().into())),
                        Double(0.1923.into()),
                    ),
                    (
                        BulkString(Some(b"b".as_ref().into())),
                        Double(0.0012.into()),
                    ),
                ])),
            )]),
        );

        let encoded = RespParser::encode(&attribute);

        assert_eq!(
            encoded,
            "|1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n*2\r\n:2039123\r\n:9543892\r\n"
        );
    }

    #[test]
    fn test_decode_set() {
        let set = b"~2\r\n$5\r\nhello\r\n$5\r\nworld\r\n";
        let decoded = RespParser::decode(set);

        assert_eq!(
            decoded,
            Some(Set(BTreeSet::from([
                BulkString(Some(b"hello".as_ref().into())),
                BulkString(Some(b"world".as_ref().into()))
            ])))
        );
    }

    #[test]
    fn test_encode_set() {
        let set = Set(BTreeSet::from([
            BulkString(Some(b"hello".as_ref().into())),
            BulkString(Some(b"world".as_ref().into())),
        ]));
        let encoded = RespParser::encode(&set);

        assert_eq!(encoded, "~2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
    }

    #[test]
    fn test_decode_push() {
        let push = b">2\r\n$5\r\nhello\r\n$5\r\nworld\r\n";
        let decoded = RespParser::decode(push);

        assert_eq!(
            decoded,
            Some(Push(vec![
                BulkString(Some(b"hello".as_ref().into())),
                BulkString(Some(b"world".as_ref().into()))
            ]))
        );
    }

    #[test]
    fn test_encode_push() {
        let push = Push(vec![
            BulkString(Some(b"hello".as_ref().into())),
            BulkString(Some(b"world".as_ref().into())),
        ]);
        let encoded = RespParser::encode(&push);

        assert_eq!(encoded, ">2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
    }

    #[test]
    fn test_simplified_decode() {
        let encoded = b"*2\r\n$4\r\nECHO\r\n$3\r\nhey\r\n";
        let decoded = RespParser::simplified_decode(encoded);

        assert_eq!(decoded, Some(vec![b"ECHO".as_ref(), b"hey".as_ref()]));
    }
}
