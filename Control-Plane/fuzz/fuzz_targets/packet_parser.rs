#![no_main]

use libfuzzer_sys::fuzz_target;

/// Fuzzes the binary UDP packet framing, length checks, and finite-float validation
/// matching `server/src/lobby.rs` (`handle_packet`).
fuzz_target!(|data: &[u8]| {
    if data.is_empty() || data.len() > 512 {
        return;
    }
    match data[0] {
        0x01 if data.len() == 9 => {
            let _player_id = u32::from_le_bytes(data[1..5].try_into().unwrap());
            let _lobby_id = u32::from_le_bytes(data[5..9].try_into().unwrap());
        }
        0x06 if data.len() >= 29 => {
            let _proto = u16::from_le_bytes(data[1..3].try_into().unwrap());
            let _player_id = u32::from_le_bytes(data[3..7].try_into().unwrap());
            let _lobby_id = u32::from_le_bytes(data[7..11].try_into().unwrap());
            let ticket_len = u16::from_le_bytes(data[27..29].try_into().unwrap()) as usize;
            if data.len() == 29 + ticket_len {
                let _ticket_slice = &data[29..];
            }
        }
        0x02 if data.len() == 50 => {
            let floats = [
                f32::from_le_bytes(data[17..21].try_into().unwrap()),
                f32::from_le_bytes(data[21..25].try_into().unwrap()),
                f32::from_le_bytes(data[25..29].try_into().unwrap()),
                f32::from_le_bytes(data[29..33].try_into().unwrap()),
                f32::from_le_bytes(data[33..37].try_into().unwrap()),
                f32::from_le_bytes(data[37..41].try_into().unwrap()),
                f32::from_le_bytes(data[41..45].try_into().unwrap()),
                f32::from_le_bytes(data[45..49].try_into().unwrap()),
            ];
            let _all_finite = floats.iter().all(|f| f.is_finite());
        }
        0x03 if data.len() == 43 => {
            let floats = [
                f32::from_le_bytes(data[19..23].try_into().unwrap()),
                f32::from_le_bytes(data[23..27].try_into().unwrap()),
                f32::from_le_bytes(data[27..31].try_into().unwrap()),
                f32::from_le_bytes(data[31..35].try_into().unwrap()),
                f32::from_le_bytes(data[35..39].try_into().unwrap()),
                f32::from_le_bytes(data[39..43].try_into().unwrap()),
            ];
            let _all_finite = floats.iter().all(|f| f.is_finite());
        }
        0x05 if data.len() == 13 => {
            let _ts = u64::from_le_bytes(data[5..13].try_into().unwrap());
        }
        _ => {}
    }
});
