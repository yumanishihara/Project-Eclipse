//! Chrome's Native Messaging frames: a 32-bit length in native byte order, then
//! UTF-8 JSON. The connection between host and desktop application uses the same
//! frames.

use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Above the largest possible policy (a full blocklist of the longest entries has about
/// 300 KB) and below Chrome's limit of 1 MB for host messages.
pub const MAX_FRAME: usize = 512 * 1024;
/// A longer announced length means that the stream is not made of frames.
const MAX_SKIP: u64 = 64 * 1024 * 1024;

#[derive(Debug)]
pub enum FrameError {
    /// The message was skipped. The next frame can be read.
    TooLarge,
    /// The stream cannot be used any more.
    Broken(io::Error),
}

/// Returns `None` when the other side closed the stream between two frames.
pub async fn read_frame(reader: &mut (impl AsyncRead + Unpin)) -> Result<Option<Vec<u8>>, FrameError> {
    let mut header = [0u8; 4];
    let mut filled = 0;
    while filled < header.len() {
        match reader.read(&mut header[filled..]).await.map_err(FrameError::Broken)? {
            0 if filled == 0 => return Ok(None),
            0 => return Err(FrameError::Broken(io::ErrorKind::UnexpectedEof.into())),
            count => filled += count,
        }
    }
    let length = u32::from_ne_bytes(header);
    if length as usize > MAX_FRAME {
        if u64::from(length) > MAX_SKIP {
            return Err(FrameError::Broken(io::ErrorKind::InvalidData.into()));
        }
        let skipped = tokio::io::copy(&mut reader.take(length.into()), &mut tokio::io::sink()).await;
        return match skipped {
            Ok(count) if count == u64::from(length) => Err(FrameError::TooLarge),
            Ok(_) => Err(FrameError::Broken(io::ErrorKind::UnexpectedEof.into())),
            Err(error) => Err(FrameError::Broken(error)),
        };
    }
    let mut data = vec![0; length as usize];
    reader.read_exact(&mut data).await.map_err(FrameError::Broken)?;
    Ok(Some(data))
}

pub async fn write_frame(writer: &mut (impl AsyncWrite + Unpin), data: &[u8]) -> io::Result<()> {
    if data.len() > MAX_FRAME {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // One write, so that frames cannot be torn apart by a cancelled task.
    let mut frame = Vec::with_capacity(data.len() + 4);
    frame.extend((data.len() as u32).to_ne_bytes());
    frame.extend(data);
    writer.write_all(&frame).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frames_round_trip() {
        let (mut left, mut right) = tokio::io::duplex(64);
        let task = tokio::spawn(async move {
            write_frame(&mut left, "{\"a\":\"ü\"}".as_bytes()).await.unwrap();
            write_frame(&mut left, b"").await.unwrap();
        });
        assert_eq!(read_frame(&mut right).await.unwrap().unwrap(), "{\"a\":\"ü\"}".as_bytes());
        assert_eq!(read_frame(&mut right).await.unwrap().unwrap(), b"");
        assert!(read_frame(&mut right).await.unwrap().is_none());
        task.await.unwrap();
    }

    #[tokio::test]
    async fn oversized_frames_are_skipped() {
        let mut data = ((MAX_FRAME + 1) as u32).to_ne_bytes().to_vec();
        data.extend(vec![b'x'; MAX_FRAME + 1]);
        data.extend(2u32.to_ne_bytes());
        data.extend(b"{}");
        let mut reader = data.as_slice();
        assert!(matches!(read_frame(&mut reader).await, Err(FrameError::TooLarge)));
        assert_eq!(read_frame(&mut reader).await.unwrap().unwrap(), b"{}");
        assert!(write_frame(&mut Vec::new(), &vec![0; MAX_FRAME + 1]).await.is_err());
    }

    #[tokio::test]
    async fn broken_streams_are_reported() {
        for data in [&b"\x01"[..], &b"\x05\x00\x00\x00ab"[..], &b"\xff\xff\xff\xff"[..]] {
            assert!(matches!(read_frame(&mut &data[..]).await, Err(FrameError::Broken(_))));
        }
    }
}
