//! Hand-made ZIP files, so that a test can hold a member no writer would produce: a path
//! that climbs out, a link, a Windows reparse point.

pub(crate) struct Member<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
    /// 3 is Unix, 0 is MS-DOS and Windows.
    pub host: u8,
    pub attributes: u32,
}

impl<'a> Member<'a> {
    pub(crate) fn file(name: &'a str, data: &'a [u8]) -> Self {
        Self {
            name,
            data,
            host: 3,
            attributes: 0o100_644 << 16,
        }
    }

    pub(crate) fn link(name: &'a str, target: &'a str) -> Self {
        Self {
            name,
            data: target.as_bytes(),
            host: 3,
            attributes: 0o120_777 << 16,
        }
    }

    pub(crate) fn reparse_point(name: &'a str) -> Self {
        Self {
            name,
            data: b"",
            host: 0,
            attributes: 0x400,
        }
    }
}

fn u16le(out: &mut Vec<u8>, value: u16) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn u32le(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}

const DOS_DATE_1980: u16 = 0x21;

pub(crate) fn zip(members: &[Member<'_>]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for member in members {
        let offset = out.len() as u32;
        let crc = crc32fast::hash(member.data);
        let size = member.data.len() as u32;
        let name = member.name.as_bytes();
        u32le(&mut out, 0x0403_4b50);
        u16le(&mut out, 20);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, 0);
        u16le(&mut out, DOS_DATE_1980);
        u32le(&mut out, crc);
        u32le(&mut out, size);
        u32le(&mut out, size);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(member.data);

        u32le(&mut directory, 0x0201_4b50);
        u16le(&mut directory, (u16::from(member.host) << 8) | 20);
        u16le(&mut directory, 20);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u16le(&mut directory, DOS_DATE_1980);
        u32le(&mut directory, crc);
        u32le(&mut directory, size);
        u32le(&mut directory, size);
        u16le(&mut directory, name.len() as u16);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u16le(&mut directory, 0);
        u32le(&mut directory, member.attributes);
        u32le(&mut directory, offset);
        directory.extend_from_slice(name);
    }
    let start = out.len() as u32;
    out.extend_from_slice(&directory);
    u32le(&mut out, 0x0605_4b50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, members.len() as u16);
    u16le(&mut out, members.len() as u16);
    u32le(&mut out, directory.len() as u32);
    u32le(&mut out, start);
    u16le(&mut out, 0);
    out
}
