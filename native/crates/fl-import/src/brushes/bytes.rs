//! A reader that never goes past the end of its bytes (`src/brushes/import/bytes.ts`). Every brush format is read through this, so a
//! damaged or hostile file ends in a plain message and never in a crash, a huge allocation or a read of something that is not there.

use super::types::{R, problem};

pub struct Reader<'a> {
    pub bytes: &'a [u8],
    pub pos: usize,
    /// Said when the file ends too soon, as "that ___ ends too soon".
    what: &'static str,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], pos: usize, what: &'static str) -> Reader<'a> {
        Reader { bytes, pos, what }
    }
    pub fn left(&self) -> usize {
        self.bytes.len().saturating_sub(self.pos)
    }
    fn need(&self, n: usize) -> R<()> {
        if self.pos.checked_add(n).is_none_or(|e| e > self.bytes.len()) {
            return problem(format!("That {} ends too soon, so it is probably damaged or only partly downloaded.", self.what));
        }
        Ok(())
    }
    pub fn u8(&mut self) -> R<u8> {
        self.need(1)?;
        self.pos += 1;
        Ok(self.bytes[self.pos - 1])
    }
    pub fn u16(&mut self) -> R<u16> {
        Ok(u16::from_be_bytes(self.arr::<2>()?))
    }
    pub fn i16(&mut self) -> R<i16> {
        Ok(i16::from_be_bytes(self.arr::<2>()?))
    }
    pub fn u32(&mut self) -> R<u32> {
        Ok(u32::from_be_bytes(self.arr::<4>()?))
    }
    pub fn i32(&mut self) -> R<i32> {
        Ok(i32::from_be_bytes(self.arr::<4>()?))
    }
    pub fn f64(&mut self) -> R<f64> {
        Ok(f64::from_be_bytes(self.arr::<8>()?))
    }
    fn arr<const N: usize>(&mut self) -> R<[u8; N]> {
        self.need(N)?;
        let mut a = [0u8; N];
        a.copy_from_slice(&self.bytes[self.pos..self.pos + N]);
        self.pos += N;
        Ok(a)
    }
    /// The next `n` bytes.
    pub fn take(&mut self, n: usize) -> R<&'a [u8]> {
        self.need(n)?;
        let out = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(out)
    }
    pub fn skip(&mut self, n: usize) -> R<()> {
        self.need(n)?;
        self.pos += n;
        Ok(())
    }
    /// Four characters, for a tag like 'GIMP' or '8BIM'.
    pub fn tag(&mut self) -> R<String> {
        Ok(self.take(4)?.iter().map(|b| *b as char).collect())
    }
}

/// Text from UTF-8 bytes up to the first zero, with control characters taken out.
pub fn text_of(b: &[u8]) -> String {
    let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
    let s = String::from_utf8_lossy(&b[..end]);
    s.chars().filter(|c| !(*c <= '\u{1f}' || *c == '\u{7f}')).collect::<String>().trim().to_string()
}
