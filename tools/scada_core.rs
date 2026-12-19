// SCADA telemetry framing core (shared by the host tool and the no_std
// object gate). Fixed buffers only: no heap, no std, no floating point.
//
// DNP3 link-layer frame:
//   [0x05][0x64][LEN][CTRL][DEST_LO][DEST_HI][SRC_LO][SRC_HI][HCRC_LO][HCRC_HI]
//   then 16-byte data blocks, each followed by a 16-bit CRC (little endian).
//   LEN counts CTRL..SRC (5) + payload bytes. HCRC covers the first 8 bytes.
//   CRC-16/DNP: poly 0x3D65 reflected (0xA6BC), init 0x0000, xorout 0xFFFF.
//
// IEC 61850 GOOSE-like frame (fixed 50 bytes):
//   [APPID_BE u16][LEN_BE u16 = 42][RESERVED_BE u16][STNUM_BE u32][SQNUM_BE u32]
//   [payload 32][CRC32_BE]
//   CRC-32/IEEE (poly 0xEDB88320, init/xorout 0xFFFFFFFF) covers bytes 0..46.

pub const DNP3_START1: u8 = 0x05;
pub const DNP3_START2: u8 = 0x64;
pub const DNP3_HEADER_LEN: usize = 10;
pub const DNP3_BLOCK: usize = 16;
pub const DNP3_PAYLOAD_MAX: usize = 32;
pub const DNP3_FRAME_MAX: usize = DNP3_HEADER_LEN + 2 * (DNP3_BLOCK + 2);
pub const GOOSE_HEADER_LEN: usize = 14;
pub const GOOSE_PAYLOAD_MAX: usize = 32;
pub const GOOSE_FRAME_LEN: usize = GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX + 4;
pub const GOOSE_LEN_FIELD: u16 = 42;
pub const GOOSE_APPID_MIN: u16 = 0x3000;
pub const GOOSE_APPID_MAX: u16 = 0x3FFF;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScadaError {
    Short,
    Header,
    Length,
    Bounds,
    Crc,
    Replay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GooseHeader {
    pub appid: u16,
    pub st_num: u32,
    pub sq_num: u32,
}

pub fn crc16_dnp(data: &[u8]) -> u16 {
    let mut crc: u16 = 0x0000;
    let mut i = 0usize;
    while i < data.len() {
        crc ^= data[i] as u16;
        let mut b = 0;
        while b < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xA6BC;
            } else {
                crc >>= 1;
            }
            b += 1;
        }
        i += 1;
    }
    crc ^ 0xFFFF
}

pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    let mut i = 0usize;
    while i < data.len() {
        crc ^= data[i] as u32;
        let mut b = 0;
        while b < 8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
            b += 1;
        }
        i += 1;
    }
    crc ^ 0xFFFF_FFFF
}

pub fn dnp3_frame_len(payload_len: usize) -> Result<usize, ScadaError> {
    if payload_len > DNP3_PAYLOAD_MAX {
        return Err(ScadaError::Bounds);
    }
    let blocks = (payload_len + DNP3_BLOCK - 1) / DNP3_BLOCK;
    Ok(DNP3_HEADER_LEN + blocks * (DNP3_BLOCK + 2))
}

pub fn dnp3_encode(
    out: &mut [u8],
    ctrl: u8,
    dest: u16,
    src: u16,
    payload: &[u8],
) -> Result<usize, ScadaError> {
    let plen = payload.len();
    let total = dnp3_frame_len(plen)?;
    if out.len() < total {
        return Err(ScadaError::Short);
    }
    let len_field = (5 + plen) as u8;
    out[0] = DNP3_START1;
    out[1] = DNP3_START2;
    out[2] = len_field;
    out[3] = ctrl;
    out[4] = (dest & 0xFF) as u8;
    out[5] = (dest >> 8) as u8;
    out[6] = (src & 0xFF) as u8;
    out[7] = (src >> 8) as u8;
    let hcrc = crc16_dnp(&out[0..8]);
    out[8] = (hcrc & 0xFF) as u8;
    out[9] = (hcrc >> 8) as u8;
    let mut off = DNP3_HEADER_LEN;
    let mut in_off = 0usize;
    while in_off < plen {
        let mut block = [0u8; DNP3_BLOCK];
        let mut k = 0usize;
        while k < DNP3_BLOCK && in_off + k < plen {
            block[k] = payload[in_off + k];
            k += 1;
        }
        let c = crc16_dnp(&block);
        let mut j = 0usize;
        while j < DNP3_BLOCK {
            out[off + j] = block[j];
            j += 1;
        }
        out[off + DNP3_BLOCK] = (c & 0xFF) as u8;
        out[off + DNP3_BLOCK + 1] = (c >> 8) as u8;
        off += DNP3_BLOCK + 2;
        in_off += k;
    }
    Ok(total)
}

pub fn dnp3_decode(frame: &[u8], payload_out: &mut [u8; DNP3_PAYLOAD_MAX]) -> Result<usize, ScadaError> {
    if frame.len() < DNP3_HEADER_LEN {
        return Err(ScadaError::Short);
    }
    if frame[0] != DNP3_START1 || frame[1] != DNP3_START2 {
        return Err(ScadaError::Header);
    }
    let len_field = frame[2] as usize;
    if len_field < 5 || len_field > 5 + DNP3_PAYLOAD_MAX {
        return Err(ScadaError::Length);
    }
    let plen = len_field - 5;
    let expected = dnp3_frame_len(plen)?;
    if frame.len() < expected {
        return Err(ScadaError::Short);
    }
    if frame.len() != expected {
        return Err(ScadaError::Length);
    }
    let hcrc = (frame[8] as u16) | ((frame[9] as u16) << 8);
    if hcrc != crc16_dnp(&frame[0..8]) {
        return Err(ScadaError::Crc);
    }
    let blocks = (plen + DNP3_BLOCK - 1) / DNP3_BLOCK;
    let mut off = DNP3_HEADER_LEN;
    let mut out_off = 0usize;
    let mut b = 0usize;
    while b < blocks {
        let block = &frame[off..off + DNP3_BLOCK];
        let c = (frame[off + DNP3_BLOCK] as u16) | ((frame[off + DNP3_BLOCK + 1] as u16) << 8);
        if c != crc16_dnp(block) {
            return Err(ScadaError::Crc);
        }
        let mut j = 0usize;
        while j < DNP3_BLOCK && out_off < plen {
            payload_out[out_off] = block[j];
            out_off += 1;
            j += 1;
        }
        off += DNP3_BLOCK + 2;
        b += 1;
    }
    Ok(plen)
}

pub fn goose_encode(
    out: &mut [u8],
    appid: u16,
    st_num: u32,
    sq_num: u32,
    payload: &[u8],
) -> Result<usize, ScadaError> {
    if appid < GOOSE_APPID_MIN || appid > GOOSE_APPID_MAX {
        return Err(ScadaError::Header);
    }
    let plen = payload.len();
    if plen > GOOSE_PAYLOAD_MAX {
        return Err(ScadaError::Bounds);
    }
    if out.len() < GOOSE_FRAME_LEN {
        return Err(ScadaError::Short);
    }
    out[0] = (appid >> 8) as u8;
    out[1] = (appid & 0xFF) as u8;
    out[2] = (GOOSE_LEN_FIELD >> 8) as u8;
    out[3] = (GOOSE_LEN_FIELD & 0xFF) as u8;
    out[4] = 0;
    out[5] = 0;
    out[6] = (st_num >> 24) as u8;
    out[7] = (st_num >> 16) as u8;
    out[8] = (st_num >> 8) as u8;
    out[9] = (st_num & 0xFF) as u8;
    out[10] = (sq_num >> 24) as u8;
    out[11] = (sq_num >> 16) as u8;
    out[12] = (sq_num >> 8) as u8;
    out[13] = (sq_num & 0xFF) as u8;
    let mut i = 0usize;
    while i < plen {
        out[GOOSE_HEADER_LEN + i] = payload[i];
        i += 1;
    }
    while i < GOOSE_PAYLOAD_MAX {
        out[GOOSE_HEADER_LEN + i] = 0;
        i += 1;
    }
    let crc = crc32_ieee(&out[0..GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX]);
    out[GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX] = (crc >> 24) as u8;
    out[GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX + 1] = (crc >> 16) as u8;
    out[GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX + 2] = (crc >> 8) as u8;
    out[GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX + 3] = (crc & 0xFF) as u8;
    Ok(GOOSE_FRAME_LEN)
}

pub fn goose_decode(
    frame: &[u8],
    payload_out: &mut [u8; GOOSE_PAYLOAD_MAX],
    hdr_out: &mut GooseHeader,
) -> Result<usize, ScadaError> {
    if frame.len() < GOOSE_FRAME_LEN {
        return Err(ScadaError::Short);
    }
    if frame.len() != GOOSE_FRAME_LEN {
        return Err(ScadaError::Length);
    }
    let appid = ((frame[0] as u16) << 8) | frame[1] as u16;
    if appid < GOOSE_APPID_MIN || appid > GOOSE_APPID_MAX {
        return Err(ScadaError::Header);
    }
    let len_field = ((frame[2] as u16) << 8) | frame[3] as u16;
    if len_field != GOOSE_LEN_FIELD {
        return Err(ScadaError::Length);
    }
    let want = crc32_ieee(&frame[0..GOOSE_HEADER_LEN + GOOSE_PAYLOAD_MAX]);
    let got = ((frame[GOOSE_FRAME_LEN - 4] as u32) << 24)
        | ((frame[GOOSE_FRAME_LEN - 3] as u32) << 16)
        | ((frame[GOOSE_FRAME_LEN - 2] as u32) << 8)
        | frame[GOOSE_FRAME_LEN - 1] as u32;
    if want != got {
        return Err(ScadaError::Crc);
    }
    hdr_out.appid = appid;
    hdr_out.st_num = ((frame[6] as u32) << 24)
        | ((frame[7] as u32) << 16)
        | ((frame[8] as u32) << 8)
        | frame[9] as u32;
    hdr_out.sq_num = ((frame[10] as u32) << 24)
        | ((frame[11] as u32) << 16)
        | ((frame[12] as u32) << 8)
        | frame[13] as u32;
    let mut i = 0usize;
    while i < GOOSE_PAYLOAD_MAX {
        payload_out[i] = frame[GOOSE_HEADER_LEN + i];
        i += 1;
    }
    Ok(GOOSE_PAYLOAD_MAX)
}

// Fixed-size GOOSE replay tracker: per stream, sqNum must increase within a
// state number, and a new state number must strictly increase.
pub struct ReplayGuard {
    pub seen: bool,
    pub last_st: u32,
    pub last_sq: u32,
}

pub fn goose_replay_check(guard: &ReplayGuard, hdr: &GooseHeader) -> Result<(), ScadaError> {
    if !guard.seen {
        return Ok(());
    }
    if hdr.st_num < guard.last_st {
        return Err(ScadaError::Replay);
    }
    if hdr.st_num == guard.last_st && hdr.sq_num <= guard.last_sq {
        return Err(ScadaError::Replay);
    }
    Ok(())
}
