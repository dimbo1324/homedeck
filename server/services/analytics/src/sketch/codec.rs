use super::SketchError;

pub(super) struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub(super) fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    pub(super) fn take(&mut self, count: usize) -> Result<&'a [u8], SketchError> {
        let end = self.pos.checked_add(count).ok_or(SketchError::Truncated)?;
        let slice = self.buf.get(self.pos..end).ok_or(SketchError::Truncated)?;
        self.pos = end;
        Ok(slice)
    }

    pub(super) fn u8(&mut self) -> Result<u8, SketchError> {
        Ok(self.take(1)?[0])
    }

    pub(super) fn u32(&mut self) -> Result<u32, SketchError> {
        let bytes: [u8; 4] = self
            .take(4)?
            .try_into()
            .map_err(|_| SketchError::Truncated)?;
        Ok(u32::from_le_bytes(bytes))
    }

    pub(super) fn u64(&mut self) -> Result<u64, SketchError> {
        let bytes: [u8; 8] = self
            .take(8)?
            .try_into()
            .map_err(|_| SketchError::Truncated)?;
        Ok(u64::from_le_bytes(bytes))
    }

    pub(super) fn varint(&mut self) -> Result<u64, SketchError> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(SketchError::Malformed("a varint longer than 64 bits"))
    }

    pub(super) fn varint_usize(&mut self) -> Result<usize, SketchError> {
        usize::try_from(self.varint()?).map_err(|_| SketchError::Malformed("a length beyond usize"))
    }

    pub(super) fn expect_header(
        &mut self,
        magic: &'static [u8; 4],
        name: &'static str,
        version: u8,
    ) -> Result<(), SketchError> {
        if self.take(4)? != magic {
            return Err(SketchError::BadMagic(name));
        }
        let found = self.u8()?;
        if found != version {
            return Err(SketchError::Version(found));
        }
        Ok(())
    }
}

pub(super) fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}
