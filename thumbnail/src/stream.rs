//! A single-cursor, read-only view of the Shell-owned IStream. No paths or writes are exposed.

use std::io::{self, Read, Seek, SeekFrom};
use windows::core::HRESULT;
use windows::Win32::System::Com::{IStream, STREAM_SEEK, STREAM_SEEK_END, STREAM_SEEK_SET};

const MAX_STREAM_LEN: u64 = u32::MAX as u64;
const MAX_TOTAL_READ: u64 = 256 * 1024 * 1024;
const MAX_READ_CALL: usize = 256 * 1024;
const MAX_COM_CALLS: u32 = 65_536;

pub(crate) struct Reader<'a> {
    stream: &'a IStream,
    len: u64,
    pos: u64,
    known_pos: bool,
    remaining_bytes: u64,
    remaining_calls: u32,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(stream: &'a IStream) -> io::Result<Self> {
        let len = raw_seek(stream, 0, STREAM_SEEK_END)?;
        if len > MAX_STREAM_LEN {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "document stream too large",
            ));
        }
        if raw_seek(stream, 0, STREAM_SEEK_SET)? != 0 {
            return Err(invalid_position());
        }
        Ok(Self {
            stream,
            len,
            pos: 0,
            known_pos: true,
            remaining_bytes: MAX_TOTAL_READ,
            remaining_calls: MAX_COM_CALLS,
        })
    }

    fn charge_call(&mut self) -> io::Result<()> {
        self.remaining_calls = self.remaining_calls.checked_sub(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "IStream call budget exhausted")
        })?;
        Ok(())
    }
}

fn raw_seek(stream: &IStream, offset: i64, origin: STREAM_SEEK) -> io::Result<u64> {
    let mut pos = 0;
    unsafe { stream.Seek(offset, origin, Some(&mut pos)) }.map_err(io::Error::other)?;
    Ok(pos)
}

fn invalid_position() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "IStream returned an unexpected position",
    )
}

fn read_error(hr: HRESULT) -> io::Error {
    io::Error::other(windows::core::Error::from_hresult(hr))
}

impl Read for Reader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.pos == self.len {
            return Ok(0);
        }
        if !self.known_pos {
            return Err(invalid_position());
        }
        if self.remaining_bytes == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "IStream read budget exhausted",
            ));
        }
        let request = (buf.len().min(MAX_READ_CALL) as u64)
            .min(self.len - self.pos)
            .min(self.remaining_bytes) as u32;
        let mut got = 0;
        self.charge_call()?;
        let hr = unsafe {
            self.stream
                .Read(buf.as_mut_ptr().cast(), request, Some(&mut got))
        };
        if hr.is_err() {
            self.known_pos = false;
            return Err(read_error(hr));
        }
        if got > request {
            self.known_pos = false;
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "IStream overreported bytes read",
            ));
        }
        // S_FALSE is a successful short read; return the actual count, including zero at EOF.
        self.pos += u64::from(got);
        self.remaining_bytes -= u64::from(got);
        Ok(got as usize)
    }
}

impl Seek for Reader<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let pos = match from {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
        }
        .filter(|&pos| pos <= self.len)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek outside EPUB stream"))?;

        if self.known_pos && pos == self.pos {
            return Ok(pos);
        }
        self.charge_call()?;
        self.known_pos = false;
        // The length cap ensures a lossless cast. Use absolute seeks, never delegate unchecked
        // addition/subtraction to the stream implementation.
        if raw_seek(self.stream, pos as i64, STREAM_SEEK_SET)? != pos {
            return Err(invalid_position());
        }
        self.known_pos = true;
        self.pos = pos;
        Ok(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::SHCreateMemStream;

    #[test]
    fn read_seek_and_limits() {
        let stream = unsafe { SHCreateMemStream(Some(b"epub")) }.unwrap();
        let mut reader = Reader::new(&stream).unwrap();
        assert_eq!(reader.seek(SeekFrom::End(-2)).unwrap(), 2);
        assert!(reader.seek(SeekFrom::Current(i64::MIN)).is_err());
        assert!(reader.seek(SeekFrom::Start(u64::MAX)).is_err());
        assert!(reader.seek(SeekFrom::End(1)).is_err());
        let mut buf = [0; 8];
        assert_eq!(reader.read(&mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], b"ub");
        assert_eq!(reader.read(&mut buf).unwrap(), 0);
        assert_eq!(reader.seek(SeekFrom::Start(0)).unwrap(), 0);
        reader.remaining_bytes = 1;
        assert_eq!(reader.read(&mut buf).unwrap(), 1);
        assert_eq!(buf[0], b'e');
        assert!(reader.read(&mut buf).is_err());
        reader.remaining_calls = 0;
        assert!(reader.seek(SeekFrom::Start(0)).is_err());
    }
}
