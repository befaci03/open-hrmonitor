const ALPHABET: &[u8; 91] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!#$%&()*+,./:;<=>?@[]^_`{|}~\"";

/// Turn a frame into text, for what lies in between and only lets text through.
pub fn to_base91(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len() * 5 / 4 + 2);
    let (mut queue, mut bits) = (0u32, 0);
    let mut put = |value: u32| text.push(ALPHABET[value as usize] as char);
    for byte in bytes {
        queue |= u32::from(*byte) << bits;
        bits += 8;
        if bits > 13 {
            // 13 bits, or 14 if they are small enough to fit.
            let size = if queue & 8191 > 88 { 13 } else { 14 };
            let value = queue & ((1 << size) - 1);
            queue >>= size;
            bits -= size;
            put(value % 91);
            put(value / 91);
        }
    }
    if bits > 0 {
        put(queue % 91);
        if bits > 7 || queue > 90 {
            put(queue / 91);
        }
    }
    text
}

/// The way back. Returns nothing if that is not Base91.
pub fn from_base91(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len());
    let (mut queue, mut bits, mut first) = (0u32, 0, None);
    for char in text.bytes() {
        let digit = ALPHABET.iter().position(|one| *one == char)? as u32;
        let Some(low) = first.take() else {
            first = Some(digit);
            continue;
        };
        let value = low + digit * 91;
        queue |= value << bits;
        bits += if value & 8191 > 88 { 13 } else { 14 };
        while bits > 7 {
            bytes.push(queue as u8);
            queue >>= 8;
            bits -= 8;
        }
    }
    if let Some(low) = first {
        bytes.push((queue | low << bits) as u8);
    }
    Some(bytes)
}
