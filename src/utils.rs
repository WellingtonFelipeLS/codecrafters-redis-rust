use bytes::Bytes;

pub fn get_f64(slice: Bytes) -> Option<f64> {
    slice
        .iter()
        .map(|&x| x as char)
        .collect::<String>()
        .parse::<f64>()
        .ok()
}

pub fn get_usize(slice: Bytes) -> Option<usize> {
    slice.iter().try_fold(0, |acc, byte| {
        if byte.is_ascii_digit() {
            Some(acc * 10 + (byte - b'0') as usize)
        } else {
            None
        }
    })
}

pub fn get_i64(slice: Bytes) -> Option<i64> {
    let (skip, multiplier) = match slice.first() {
        Some(b'+') => (1, 1),
        Some(b'-') => (1, -1),
        _ => (0, 1),
    };

    slice
        .iter()
        .skip(skip)
        .try_fold(0, |acc, byte| {
            if byte.is_ascii_digit() {
                Some(acc * 10 + (byte - b'0') as i64)
            } else {
                None
            }
        })
        .map(|x| x * multiplier)
}

pub fn usize_to_ascii_digit_bytes(value: usize) -> Vec<u8> {
    if value == 0 {
        return vec![b'0'];
    }
    let mut bytes = Vec::new();
    let mut quot = value;
    let mut rem;

    while quot != 0 {
        rem = quot % 10;
        quot /= 10;

        bytes.push(rem as u8 + b'0');
    }

    bytes.reverse();

    bytes
}

pub fn i64_to_ascii_digit_bytes(value: i64) -> Vec<u8> {
    if value == 0 {
        return vec![b'0'];
    }
    let mut bytes = Vec::new();
    let mut quot = value;
    let mut rem;

    while quot != 0 {
        rem = quot % 10;
        quot /= 10;

        bytes.push(rem as u8 + b'0');
    }

    if value < 0 {
        bytes.push(b'-');
    }

    bytes.reverse();

    bytes
}
