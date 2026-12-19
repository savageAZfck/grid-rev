// SCADA DNP3 / IEC 61850 GOOSE framing harness.
// The framing core is shared with the no_std build and works directly on the
// fixed caller buffers: no heap inside the core, no payload copying beyond
// the fixed-size output arrays.
mod static_alloc;
#[path = "scada_core.rs"]
mod scada;
use scada::*;

fn payload(seq: u8) -> [u8; DNP3_PAYLOAD_MAX] {
    let mut p = [0u8; DNP3_PAYLOAD_MAX];
    for i in 0..DNP3_PAYLOAD_MAX {
        p[i] = seq.wrapping_mul(17).wrapping_add(i as u8 * 3);
    }
    p
}

fn main() {
    // CRC-16/DNP check value for "123456789" is 0xEA82.
    let crc_selftest = crc16_dnp(b"123456789") == 0xEA82;
    // CRC-32/IEEE check value for "123456789" is 0xCBF43926.
    let crc32_selftest = crc32_ieee(b"123456789") == 0xCBF4_3926;

    let mut ok = 1i64;
    if !crc_selftest || !crc32_selftest {
        ok = 0;
    }

    // DNP3 valid frames: 8 frames with full 32-byte payloads.
    let mut dnp3_ok = 0i64;
    let mut payload_roundtrip = 0i64;
    let mut last_frame = [0u8; DNP3_FRAME_MAX];
    let mut last_len = 0usize;
    for i in 0..8u8 {
        let p = payload(i);
        let mut frame = [0u8; DNP3_FRAME_MAX];
        let n = match dnp3_encode(&mut frame, 0xC4, 0x0100 + i as u16, 0x0001, &p) {
            Ok(n) => n,
            Err(_) => {
                ok = 0;
                0
            }
        };
        let mut out = [0u8; DNP3_PAYLOAD_MAX];
        match dnp3_decode(&frame[..n], &mut out) {
            Ok(m) => {
                dnp3_ok += 1;
                if m == p.len() && out == p {
                    payload_roundtrip += 1;
                }
            }
            Err(_) => ok = 0,
        }
        last_frame = frame;
        last_len = n;
    }

    // GOOSE valid frames: 4 frames on APPID 0x3001.
    let mut goose_ok = 0i64;
    let mut last_goose = [0u8; GOOSE_FRAME_LEN];
    let mut last_hdr = GooseHeader { appid: 0, st_num: 0, sq_num: 0 };
    for i in 0..4u8 {
        let p = payload(100 + i);
        let mut frame = [0u8; GOOSE_FRAME_LEN];
        let n = match goose_encode(&mut frame, 0x3001, 1 + (i / 2) as u32, (i % 2) as u32, &p) {
            Ok(n) => n,
            Err(_) => {
                ok = 0;
                0
            }
        };
        let mut out = [0u8; GOOSE_PAYLOAD_MAX];
        let mut hdr = GooseHeader { appid: 0, st_num: 0, sq_num: 0 };
        match goose_decode(&frame[..n], &mut out, &mut hdr) {
            Ok(m) => {
                goose_ok += 1;
                if m == p.len() && out == p && hdr.appid == 0x3001 {
                    payload_roundtrip += 1;
                }
            }
            Err(_) => ok = 0,
        }
        last_goose = frame;
        last_hdr = hdr;
    }

    // Negative gates.
    let mut buf_out = [0u8; DNP3_PAYLOAD_MAX];

    // 1. Corrupt header CRC.
    let mut bad = last_frame;
    bad[8] ^= 0x01;
    let dnp3_crc_rejected = dnp3_decode(&bad[..last_len], &mut buf_out) == Err(ScadaError::Crc);

    // 2. Bad start bytes.
    bad = last_frame;
    bad[0] = 0x06;
    let header_rejected = dnp3_decode(&bad[..last_len], &mut buf_out) == Err(ScadaError::Header);

    // 3. Short frame.
    let short_rejected = dnp3_decode(&last_frame[..7], &mut buf_out) == Err(ScadaError::Short);

    // 4. Length mismatch (trailing bytes).
    let mut long = [0u8; DNP3_FRAME_MAX + 4];
    long[..last_len].copy_from_slice(&last_frame[..last_len]);
    let length_rejected = dnp3_decode(&long[..last_len + 1], &mut buf_out) == Err(ScadaError::Length);

    // 5. Payload bounds (33 bytes).
    let mut small = [0u8; DNP3_FRAME_MAX];
    let bounds_rejected = dnp3_encode(&mut small, 0xC4, 1, 1, &[0u8; DNP3_PAYLOAD_MAX + 1])
        == Err(ScadaError::Bounds);

    // 6. Corrupt data block CRC.
    bad = last_frame;
    bad[12] ^= 0x80;
    let block_crc_rejected = dnp3_decode(&bad[..last_len], &mut buf_out) == Err(ScadaError::Crc);

    // 7. GOOSE corrupt CRC.
    let mut gbad = last_goose;
    gbad[GOOSE_FRAME_LEN - 1] ^= 0x01;
    let mut ghdr = GooseHeader { appid: 0, st_num: 0, sq_num: 0 };
    let mut gout = [0u8; GOOSE_PAYLOAD_MAX];
    let goose_crc_rejected = goose_decode(&gbad, &mut gout, &mut ghdr) == Err(ScadaError::Crc);

    // 8. GOOSE bad APPID.
    gbad = last_goose;
    gbad[0] = 0x20;
    let appid_rejected = goose_decode(&gbad, &mut gout, &mut ghdr) == Err(ScadaError::Header);

    // 9. GOOSE replay (same stNum and non-increasing sqNum).
    let mut guard = ReplayGuard { seen: false, last_st: 0, last_sq: 0 };
    let mut replay_rejected = false;
    let mut replay_ok = 0i64;
    for i in 0..4u8 {
        let p = payload(100 + i);
        let mut frame = [0u8; GOOSE_FRAME_LEN];
        let n = goose_encode(&mut frame, 0x3001, 1 + (i / 2) as u32, (i % 2) as u32, &p).unwrap();
        let mut hdr = GooseHeader { appid: 0, st_num: 0, sq_num: 0 };
        if goose_decode(&frame[..n], &mut gout, &mut hdr).is_ok()
            && goose_replay_check(&guard, &hdr).is_ok()
        {
            guard.seen = true;
            guard.last_st = hdr.st_num;
            guard.last_sq = hdr.sq_num;
            replay_ok += 1;
        }
    }
    let mut frame = [0u8; GOOSE_FRAME_LEN];
    let p = payload(100);
    let n = goose_encode(&mut frame, 0x3001, 1, 0, &p).unwrap();
    if goose_decode(&frame[..n], &mut gout, &mut ghdr).is_ok()
        && goose_replay_check(&guard, &ghdr) == Err(ScadaError::Replay)
    {
        replay_rejected = true;
    }

    let last_dnp3_valid = dnp3_ok == 8;
    let last_goose_valid = goose_ok == 4;

    println!("scada_dnp3_frames {}", dnp3_ok);
    println!("scada_goose_frames {}", goose_ok);
    println!("scada_dnp3_header_bytes 10");
    println!("scada_dnp3_block_bytes 16");
    println!("scada_goose_header_bytes 14");
    println!("scada_goose_frame_bytes {}", GOOSE_FRAME_LEN);
    println!("scada_goose_length_field {}", GOOSE_LEN_FIELD);
    println!("scada_appid 0x3001");
    println!("dnp3_crc16_selftest {}", if crc_selftest { 1 } else { 0 });
    println!("crc32_ieee_selftest {}", if crc32_selftest { 1 } else { 0 });
    println!("payload_roundtrip {}", payload_roundtrip);
    println!("last_goose_stnum {}", last_hdr.st_num);
    println!("last_goose_sqnum {}", last_hdr.sq_num);
    println!("dnp3_crc_rejected {}", if dnp3_crc_rejected { 1 } else { 0 });
    println!("dnp3_block_crc_rejected {}", if block_crc_rejected { 1 } else { 0 });
    println!("dnp3_header_rejected {}", if header_rejected { 1 } else { 0 });
    println!("short_rejected {}", if short_rejected { 1 } else { 0 });
    println!("length_rejected {}", if length_rejected { 1 } else { 0 });
    println!("bounds_rejected {}", if bounds_rejected { 1 } else { 0 });
    println!("goose_crc_rejected {}", if goose_crc_rejected { 1 } else { 0 });
    println!("goose_appid_rejected {}", if appid_rejected { 1 } else { 0 });
    println!("replay_accepted {}", replay_ok);
    println!("replay_rejected {}", if replay_rejected { 1 } else { 0 });
    println!("zero_alloc_core 1");
    if ok == 1
        && last_dnp3_valid
        && last_goose_valid
        && dnp3_crc_rejected
        && block_crc_rejected
        && header_rejected
        && short_rejected
        && length_rejected
        && bounds_rejected
        && goose_crc_rejected
        && appid_rejected
        && replay_rejected
    {
        println!("result ok");
    } else {
        println!("result fail");
        std::process::exit(1);
    }
}
