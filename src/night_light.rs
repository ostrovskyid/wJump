//! How Windows keeps whether its night light is on. Undocumented, so anything that looks different is left alone. No Windows code.

/// Each of the two boxes inside each other starts with this.
const START: [u8; 4] = [0x43, 0x42, 1, 0];
/// The value has a time, then the length of the inner box.
const BEFORE_TIME: [u8; 8] = [0x0A, 2, 1, 0, 0x2A, 6, 0, 0];
const AFTER_TIME: [u8; 3] = [0x2A, 0x2B, 0x0E];
/// Only there while it is on.
const ON: [u8; 2] = [0x10, 0];

/// Where the time ends and where the inner box starts.
fn parts(data: &[u8]) -> Option<(usize, usize)> {
    let time = START.len() + 6;
    if !data.starts_with(&START) || data.get(4..time)? != &BEFORE_TIME[..6] {
        return None;
    }
    let end = time + data[time..].iter().take(10).position(|b| b & 0x80 == 0)? + 1;
    let length_at = end + AFTER_TIME.len();
    let length = *data.get(length_at)? as usize;
    let inner = length_at + 1;
    let fits = data.get(end..length_at)? == AFTER_TIME && length < 0x80 && data.len() >= inner + length && data[inner..].starts_with(&START);
    fits.then_some((end, inner))
}

pub fn is_on(data: &[u8]) -> Option<bool> {
    let (_, inner) = parts(data)?;
    Some(data[inner + START.len()..].starts_with(&ON))
}

/// The same with the light on or off. `now` is in seconds: Windows ignores what is older than it has.
pub fn with(data: &[u8], on: bool, now: u64) -> Option<Vec<u8>> {
    let ((end, inner), was) = (parts(data)?, is_on(data)?);
    let (head, body) = (START.len() + 6, inner + START.len());
    let mut out = data[..head].to_vec();
    let mut left = now;
    while left >= 0x80 {
        out.push(left as u8 | 0x80);
        left >>= 7;
    }
    out.push(left as u8);
    out.extend(&data[end..inner - 1]);
    let length = data[inner - 1] as i32 + 2 * (on as i32 - was as i32);
    out.push(length as u8);
    out.extend(START);
    if on {
        out.extend(ON);
    }
    out.extend(&data[body + if was { ON.len() } else { 0 }..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    const OFF: &str = "434201000A0201002A06A1FFA0D0062A2B0E1043420100C614A6F0C19C87F697EE0100000000";

    #[test]
    fn it_goes_on_and_off_again() {
        let off = bytes(OFF);
        assert_eq!(is_on(&off), Some(false));
        // 1778925473 is the time it has.
        let on = with(&off, true, 1778925473).unwrap();
        assert_eq!(on, bytes("434201000A0201002A06A1FFA0D0062A2B0E12434201001000C614A6F0C19C87F697EE0100000000"));
        assert_eq!((is_on(&on), with(&on, false, 1778925473)), (Some(true), Some(off.clone())));
        assert_eq!(with(&off, false, 1778925473), Some(off.clone()));
        assert_ne!(with(&off, false, 1778925474), Some(off));
    }

    #[test]
    fn anything_else_is_left_alone() {
        let off = bytes(OFF);
        assert_eq!(is_on(&[]), None);
        (0..off.len() - 4).for_each(|n| assert_eq!(with(&off[..n], true, 1), None, "{n}"));
        let mut other = off;
        other[2] = 2;
        assert_eq!(with(&other, true, 1), None);
    }
}
