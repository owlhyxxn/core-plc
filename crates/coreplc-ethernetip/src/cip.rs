pub const BOOL: u16 = 0xC1;
pub const INT: u16 = 0xC3;
pub const DINT: u16 = 0xC4;
pub const UINT: u16 = 0xC7;
pub const UDINT: u16 = 0xC8;
pub const REAL: u16 = 0xCA;
pub const STRING: u16 = 0xD0;
pub const WORD: u16 = 0xD2;
pub const DWORD: u16 = 0xD3;
pub const STRUCT: u16 = 0x02A0;

pub fn type_name(code: u16) -> String {
    let name = match code {
        BOOL => "BOOL",
        0xC2 => "SINT",
        INT => "INT",
        DINT => "DINT",
        0xC5 => "LINT",
        0xC6 => "USINT",
        UINT => "UINT",
        UDINT => "UDINT",
        0xC9 => "ULINT",
        REAL => "REAL",
        0xCB => "LREAL",
        STRING => "STRING",
        0xD1 => "BYTE",
        WORD => "WORD",
        DWORD => "DWORD (BOOL array on Logix)",
        0xD4 => "LWORD",
        STRUCT => "a structure",
        _ => return format!("type 0x{:04X}", code),
    };
    name.to_string()
}

pub fn describe_status(status: u8, extended: Option<u16>) -> &'static str {
    match (status, extended) {
        (0x04, _) => "tag does not exist, or it is not accessible from the network",
        (0x05, _) => "tag or array element does not exist",
        (0x06, _) | (0x11, _) => "reply is too large, the tag may be a string or a structure",
        (0x08, _) => "service not supported by this PLC",
        (0x0F, _) => "access denied",
        (0x13, _) => "not enough data",
        (0xFF, Some(0x2105)) => "array index is out of range",
        (0xFF, Some(0x2107)) => "data type mismatch",
        _ => "see the PLC manual",
    }
}
