use std::collections::{BTreeMap, BTreeSet};

use bytes::{Buf, BufMut, Bytes, BytesMut};
use num_bigint::{BigInt, Sign};
use ordered_float::OrderedFloat;

use crate::utils::{
    get_f64, get_i64, get_usize, i64_to_ascii_digit_bytes, usize_to_ascii_digit_bytes,
};

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Clone)]
pub enum RespType {
    SimpleString(Bytes),
    SimpleError(Bytes),
    Integer(i64),
    BulkString(Bytes),
    Array(Vec<Self>),
    Null,
    NullBulkString,
    NullArray,
    Boolean(bool),
    Double(OrderedFloat<f64>),
    BigNumber(BigInt),
    BulkError(Bytes),
    Map(BTreeMap<Self, Self>),
    Attribute(Box<Self>, BTreeMap<Self, Self>),
    Set(BTreeSet<Self>),
    Push(Vec<Self>),
}

pub struct RespParser;

impl RespParser {
    pub fn encode(message: &RespType) -> Bytes {
        use RespType::*;

        match message {
            SimpleString(string) => {
                let mut response = BytesMut::with_capacity(1 + string.len() + 2);

                response.put_u8(b'+');
                response.put_slice(string);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            SimpleError(simple_error) => {
                let mut response = BytesMut::with_capacity(1 + simple_error.len() + 2);

                response.put_u8(b'-');
                response.put_slice(simple_error);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            Integer(integer) => {
                let ascii_bytes = i64_to_ascii_digit_bytes(*integer);
                let mut response = BytesMut::with_capacity(1 + ascii_bytes.len() + 2);

                response.put_u8(b':');
                response.put_slice(&ascii_bytes);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            BulkString(bulk_string) => {
                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(bulk_string.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + bulk_string.len() + 2,
                );

                response.put_u8(b'$');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");
                response.put_slice(bulk_string);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            Array(array) => {
                let elements_in_bytes = array.iter().map(Self::encode).collect::<Vec<_>>();
                let number_of_bytes_of_elements: usize =
                    elements_in_bytes.iter().map(Bytes::len).sum();

                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(array.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + number_of_bytes_of_elements,
                );

                response.put_u8(b'*');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");

                for bytes in elements_in_bytes {
                    response.put_slice(&bytes);
                }

                response.freeze()
            }
            Null => Bytes::from_static(b"_\r\n"),
            NullBulkString => Bytes::from_static(b"$-1\r\n"),
            NullArray => Bytes::from_static(b"*-1\r\n"),

            Boolean(boolean) => {
                if *boolean {
                    Bytes::from_static(b"#t\r\n")
                } else {
                    Bytes::from_static(b"#f\r\n")
                }
            }
            Double(ordered_float) => {
                let stringified = ordered_float.to_string();
                let ascii_digit_bytes = stringified.as_bytes();

                let mut response = BytesMut::with_capacity(1 + ascii_digit_bytes.len() + 2);

                response.put_u8(b',');
                response.put_slice(ascii_digit_bytes);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            BigNumber(big_int) => {
                let stringified = big_int.to_string();
                let ascii_digit_bytes = stringified.as_bytes();

                let mut response = BytesMut::with_capacity(1 + ascii_digit_bytes.len() + 2);

                response.put_u8(b',');
                response.put_slice(big_int.to_string().as_bytes());
                response.put_slice(b"\r\n");

                response.freeze()
            }
            BulkError(bulk_error) => {
                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(bulk_error.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + bulk_error.len() + 2,
                );

                response.put_u8(b'!');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");
                response.put_slice(bulk_error);
                response.put_slice(b"\r\n");

                response.freeze()
            }
            Map(map) => {
                let elements_in_bytes = map
                    .iter()
                    .flat_map(|(k, v)| [Self::encode(k), Self::encode(v)])
                    .collect::<Vec<_>>();
                let number_of_bytes_of_elements: usize =
                    elements_in_bytes.iter().map(Bytes::len).sum();

                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(map.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + number_of_bytes_of_elements,
                );

                response.put_u8(b'%');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");

                for bytes in elements_in_bytes {
                    response.put_slice(&bytes);
                }

                response.freeze()
            }
            Attribute(data, attribute) => {
                let elements_in_bytes = attribute
                    .iter()
                    .flat_map(|(k, v)| [Self::encode(k), Self::encode(v)])
                    .collect::<Vec<_>>();
                let number_of_bytes_of_elements: usize =
                    elements_in_bytes.iter().map(Bytes::len).sum();
                let data_in_bytes = Self::encode(data);

                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(attribute.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len()
                        + 2
                        + number_of_bytes_of_elements
                        + data_in_bytes.len(),
                );

                response.put_u8(b'|');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");

                for bytes in elements_in_bytes {
                    response.put_slice(&bytes);
                }

                response.put_slice(&data_in_bytes);

                response.freeze()
            }
            Set(set) => {
                let elements_in_bytes = set.iter().map(Self::encode).collect::<Vec<_>>();
                let number_of_bytes_of_elements: usize =
                    elements_in_bytes.iter().map(Bytes::len).sum();

                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(set.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + number_of_bytes_of_elements,
                );

                response.put_u8(b'~');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");

                for bytes in elements_in_bytes {
                    response.put_slice(&bytes);
                }

                response.freeze()
            }
            Push(data) => {
                let elements_in_bytes = data.iter().map(Self::encode).collect::<Vec<_>>();
                let number_of_bytes_of_elements: usize =
                    elements_in_bytes.iter().map(Bytes::len).sum();

                let len_in_ascii_bytes = usize_to_ascii_digit_bytes(data.len());

                let mut response = BytesMut::with_capacity(
                    1 + len_in_ascii_bytes.len() + 2 + number_of_bytes_of_elements,
                );

                response.put_u8(b'>');
                response.put_slice(&len_in_ascii_bytes);
                response.put_slice(b"\r\n");

                for bytes in elements_in_bytes {
                    response.put_slice(&bytes);
                }

                response.freeze()
            }
        }
    }

    pub fn simplified_decode(mut resp: Bytes) -> Option<Vec<Bytes>> {
        if !matches!(resp.first(), Some(b'*')) {
            return None;
        }

        let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

        let number_of_elements = get_i64(resp.slice(1..first_crlf_pos))?;

        if number_of_elements.is_negative() {
            return None;
        }

        let mut array = Vec::with_capacity(number_of_elements as usize);

        let mut offset = first_crlf_pos + 3;

        for _ in 0..number_of_elements {
            resp.advance(offset);

            let next_crlf = Self::find_crfl_position(resp.clone())?;

            let length = get_i64(resp.slice(..next_crlf))?;

            resp.advance(next_crlf + 2);

            if length.is_positive() {
                let element = resp.slice(..length as usize);

                array.push(element);

                offset = length as usize + 3
            }
        }

        Some(array)
    }

    #[allow(unused)]
    pub fn decode(resp: Bytes) -> Option<RespType> {
        Self::decode_aux(resp).map(|x| x.0)
    }

    #[allow(unused)]
    fn decode_aux(resp: Bytes) -> Option<(RespType, usize)> {
        use RespType::*;

        match resp.first()? {
            b'+' => {
                let crlf_position = Self::find_crfl_position(resp.clone())?;

                Some((
                    SimpleString(resp.slice(1..crlf_position)),
                    crlf_position + 2,
                ))
            }
            b'-' => {
                let crlf_position = Self::find_crfl_position(resp.clone())?;
                Some((SimpleError(resp.slice(1..crlf_position)), crlf_position + 2))
            }
            b':' => {
                let crlf_position = Self::find_crfl_position(resp.clone())?;

                let integer = get_i64(resp.slice(1..crlf_position))?;

                Some((Integer(integer), crlf_position + 2))
            }
            b'$' | b'=' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let length = get_i64(resp.slice(1..first_crlf_pos))?;

                if length.is_negative() {
                    return Some((NullBulkString, first_crlf_pos + 2));
                }

                let final_idx = first_crlf_pos + length as usize + 2;

                let data = resp.slice(first_crlf_pos + 2..final_idx);

                Some((BulkString(data), final_idx + 2))
            }
            b'*' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let number_of_elements = get_i64(resp.slice(1..first_crlf_pos))?;

                if number_of_elements.is_negative() {
                    return Some((NullArray, first_crlf_pos + 2));
                }

                let mut array = Vec::with_capacity(number_of_elements as usize);

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(resp.slice(element_begin_idx..))?;

                    array.push(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Array(array), element_begin_idx))
            }
            b'_' => Some((Null, 3)),
            b'#' => Some((Boolean(resp[1] == b't'), 4)),
            b',' => {
                let crlf_pos = Self::find_crfl_position(resp.clone())?;

                let double = match &resp[1..crlf_pos] {
                    b"inf" => f64::INFINITY,
                    b"-inf" => f64::NEG_INFINITY,
                    b"nan" => f64::NAN,
                    _ => get_f64(resp.slice(1..crlf_pos))?,
                };

                Some((Double(OrderedFloat(double)), crlf_pos + 2))
            }
            b'(' => {
                let crlf_pos = Self::find_crfl_position(resp.clone())?;

                let sign = match resp[1] {
                    b'-' => Sign::Minus,
                    _ => Sign::Plus,
                };

                let big_number =
                    BigInt::new(sign, resp[1..crlf_pos].iter().map(|&x| x as u32).collect());

                Some((BigNumber(big_number), crlf_pos + 2))
            }
            b'!' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let length = get_i64(resp.slice(1..first_crlf_pos))?;

                if length.is_negative() {
                    return Some((Null, first_crlf_pos + 2));
                }

                let final_idx = first_crlf_pos + length as usize + 2;

                let data = resp.slice(first_crlf_pos + 2..final_idx);

                Some((BulkError(data), final_idx + 2))
            }
            b'%' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let number_of_elements = get_usize(resp.slice(1..first_crlf_pos))?;

                let mut map = BTreeMap::new();

                let mut key_begin_idx = first_crlf_pos + 2;

                let mut value_begin_idx;

                for _ in 0..number_of_elements {
                    let (key, associated_value_begin_idx) =
                        Self::decode_aux(resp.slice(key_begin_idx..))?;

                    value_begin_idx = key_begin_idx + associated_value_begin_idx;

                    let (value, next_key_begin_idx) =
                        Self::decode_aux(resp.slice(value_begin_idx..))?;

                    map.insert(key, value);

                    key_begin_idx = value_begin_idx + next_key_begin_idx;
                }

                Some((Map(map), key_begin_idx))
            }
            b'|' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let number_of_elements = get_usize(resp.slice(1..first_crlf_pos))?;

                let mut attribute = BTreeMap::new();

                let mut key_begin_idx = first_crlf_pos + 2;

                let mut value_begin_idx;

                for _ in 0..number_of_elements {
                    let (key, associated_value_begin_idx) =
                        Self::decode_aux(resp.slice(key_begin_idx..))?;

                    value_begin_idx = key_begin_idx + associated_value_begin_idx;

                    let (value, next_key_begin_idx) =
                        Self::decode_aux(resp.slice(value_begin_idx..))?;

                    attribute.insert(key, value);

                    key_begin_idx = value_begin_idx + next_key_begin_idx;
                }

                let (data, next_idx) = Self::decode_aux(resp.slice(key_begin_idx..))?;

                Some((Attribute(Box::new(data), attribute), next_idx))
            }
            b'~' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let number_of_elements = get_usize(resp.slice(1..first_crlf_pos))?;

                let mut set = BTreeSet::new();

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(resp.slice(element_begin_idx..))?;

                    set.insert(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Set(set), element_begin_idx))
            }
            b'>' => {
                let first_crlf_pos = Self::find_crfl_position(resp.clone())?;

                let number_of_elements = get_usize(resp.slice(1..first_crlf_pos))?;

                let mut array = Vec::with_capacity(number_of_elements);

                let mut element_begin_idx = first_crlf_pos + 2;

                for _ in 0..number_of_elements {
                    let (element, next_element_begin_idx) =
                        Self::decode_aux(resp.slice(element_begin_idx..))?;

                    array.push(element);

                    element_begin_idx += next_element_begin_idx;
                }

                Some((Push(array), element_begin_idx))
            }
            _ => None,
        }
    }

    fn find_crfl_position(slice: Bytes) -> Option<usize> {
        slice.windows(2).position(|x| x == b"\r\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RespType::*;

    #[test]
    fn test_decode_simple_string() {
        let simple_string = Bytes::from_static(b"+OK\r\n");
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
        let simple_error = Bytes::from_static(b"-Error message\r\n");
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
        let integer = Bytes::from_static(b":1000\r\n");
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
        let empty_bulk_string = Bytes::from_static(b"$0\r\n\r\n");
        let decoded = RespParser::decode(empty_bulk_string);

        assert_eq!(decoded, Some(BulkString(b"".as_ref().into())));
    }

    #[test]
    fn test_encode_empty_bulk_string() {
        let empty_bulk_string = BulkString(b"".as_ref().into());
        let encoded = RespParser::encode(&empty_bulk_string);

        assert_eq!(encoded, "$0\r\n\r\n");
    }

    #[test]
    fn test_decode_bulk_string() {
        let bulk_string = Bytes::from_static(b"$5\r\nhello\r\n");
        let decoded = RespParser::decode(bulk_string);

        assert_eq!(decoded, Some(BulkString(b"hello".as_ref().into())));
    }

    #[test]
    fn test_encode_bulk_string() {
        let bulk_string = BulkString(b"hello".as_ref().into());
        let encoded = RespParser::encode(&bulk_string);

        assert_eq!(encoded, "$5\r\nhello\r\n");
    }

    #[test]
    fn test_decode_empty_array() {
        let empty_array = Bytes::from_static(b"*0\r\n");
        let decoded = RespParser::decode(empty_array);

        assert_eq!(decoded, Some(Array(Vec::new())));
    }

    #[test]
    fn test_encode_empty_array() {
        let empty_array = Array(Vec::new());
        let encoded = RespParser::encode(&empty_array);

        assert_eq!(encoded, "*0\r\n");
    }

    #[test]
    fn test_decode_array() {
        let array = Bytes::from_static(b"*2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
        let decoded = RespParser::decode(array);

        assert_eq!(
            decoded,
            Some(Array(vec![
                BulkString(b"hello".as_ref().into()),
                BulkString(b"world".as_ref().into())
            ]))
        );
    }

    #[test]
    fn test_encode_array() {
        let array = Array(vec![
            BulkString(b"hello".as_ref().into()),
            BulkString(b"world".as_ref().into()),
        ]);
        let encoded = RespParser::encode(&array);

        assert_eq!(
            encoded,
            Bytes::from_static(b"*2\r\n$5\r\nhello\r\n$5\r\nworld\r\n")
        );
    }

    #[test]
    fn test_decode_null() {
        let null = Bytes::from_static(b"_\r\n");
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
        let boolean = Bytes::from_static(b"#t\r\n");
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
        let double = Bytes::from_static(b",1.23\r\n");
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
        let empty_bulk_error = Bytes::from_static(b"!0\r\n\r\n");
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
        let bulk_error = Bytes::from_static(b"!21\r\nSYNTAX invalid syntax\r\n");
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
        let map = Bytes::from_static(b"%2\r\n+first\r\n:1\r\n+second\r\n:2\r\n");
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
        let map = Bytes::from_static(
            b"%1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n",
        );
        let decoded = RespParser::decode(map);

        assert_eq!(
            decoded,
            Some(Map(BTreeMap::from([(
                SimpleString(b"key-popularity".as_ref().into()),
                Map(BTreeMap::from([
                    (BulkString(b"a".as_ref().into()), Double(0.1923.into())),
                    (BulkString(b"b".as_ref().into()), Double(0.0012.into())),
                ])),
            )])))
        )
    }

    #[test]
    fn test_encode_map_with_collection() {
        let map = Map(BTreeMap::from([(
            SimpleString(b"key-popularity".as_ref().into()),
            Map(BTreeMap::from([
                (BulkString(b"a".as_ref().into()), Double(0.1923.into())),
                (BulkString(b"b".as_ref().into()), Double(0.0012.into())),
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
        let attribute = Bytes::from_static(b"|1\r\n+key-popularity\r\n%2\r\n$1\r\na\r\n,0.1923\r\n$1\r\nb\r\n,0.0012\r\n*2\r\n:2039123\r\n:9543892\r\n");
        let decoded = RespParser::decode(attribute);

        assert_eq!(
            decoded,
            Some(Attribute(
                Array(vec![Integer(2039123), Integer(9543892)]).into(),
                BTreeMap::from([(
                    SimpleString(b"key-popularity".as_ref().into()),
                    Map(BTreeMap::from([
                        (BulkString(b"a".as_ref().into()), Double(0.1923.into())),
                        (BulkString(b"b".as_ref().into()), Double(0.0012.into()))
                    ]))
                )])
            ))
        );
    }

    #[test]
    fn test_encode_attribute() {
        let attribute = Attribute(
            Array(vec![Integer(2039123), Integer(9543892)]).into(),
            BTreeMap::from([(
                SimpleString(b"key-popularity".as_ref().into()),
                Map(BTreeMap::from([
                    (BulkString(b"a".as_ref().into()), Double(0.1923.into())),
                    (BulkString(b"b".as_ref().into()), Double(0.0012.into())),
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
        let set = Bytes::from_static(b"~2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
        let decoded = RespParser::decode(set);

        assert_eq!(
            decoded,
            Some(Set(BTreeSet::from([
                BulkString(b"hello".as_ref().into()),
                BulkString(b"world".as_ref().into())
            ])))
        );
    }

    #[test]
    fn test_encode_set() {
        let set = Set(BTreeSet::from([
            BulkString(b"hello".as_ref().into()),
            BulkString(b"world".as_ref().into()),
        ]));
        let encoded = RespParser::encode(&set);

        assert_eq!(encoded, "~2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
    }

    #[test]
    fn test_decode_push() {
        let push = Bytes::from_static(b">2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
        let decoded = RespParser::decode(push);

        assert_eq!(
            decoded,
            Some(Push(vec![
                BulkString(b"hello".as_ref().into()),
                BulkString(b"world".as_ref().into())
            ]))
        );
    }

    #[test]
    fn test_encode_push() {
        let push = Push(vec![
            BulkString(b"hello".as_ref().into()),
            BulkString(b"world".as_ref().into()),
        ]);
        let encoded = RespParser::encode(&push);

        assert_eq!(encoded, ">2\r\n$5\r\nhello\r\n$5\r\nworld\r\n");
    }

    #[test]
    fn test_simplified_decode() {
        let encoded = Bytes::from_static(b"*2\r\n$4\r\nECHO\r\n$3\r\nhey\r\n");
        let decoded = RespParser::simplified_decode(encoded);

        assert_eq!(
            decoded,
            Some(vec![b"ECHO".as_ref().into(), b"hey".as_ref().into()])
        );
    }
}
