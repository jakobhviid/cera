//! A frame: eight bytes of lengths, then a head of JSON, then a tail of raw bytes.
//!
//! ```text
//! [head length: u32, big-endian][tail length: u32, big-endian][head: UTF-8 JSON][tail: bytes]
//! ```
//!
//! The head is serde's JSON, readable in a log when debugging; a picture, a body or a file's bytes ride as the tail,
//! never as base64 in the head (docs/design/mac-process-model.md, 3, rule 1). A frame past [`LONGEST_HEAD`] or
//! [`LONGEST_TAIL`] ends the connection unread: no message of the wire's comes near either.

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};

/// The longest head read: a snapshot of thousands of rows is a few megabytes.
pub const LONGEST_HEAD: usize = 16 << 20;

/// The longest tail read: Proton's largest attachment, with room.
pub const LONGEST_TAIL: usize = 64 << 20;

/// One frame, as read or to be written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    /// JSON.
    pub head: Vec<u8>,
    /// Raw bytes, often none.
    pub tail: Vec<u8>,
}

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("the connection ended")]
    Ended,
    #[error("the connection failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("a frame's {part} of {length} bytes is longer than the wire allows")]
    TooLong { part: &'static str, length: usize },
    #[error("a frame's head is not the message it should be: {0}")]
    Head(#[from] serde_json::Error),
}

impl Frame {
    /// A frame of `message` with no tail.
    pub fn of(message: &impl Serialize) -> Result<Self, FrameError> {
        Ok(Self { head: serde_json::to_vec(message)?, tail: Vec::new() })
    }

    /// A frame of `message` with `tail`.
    pub fn with_tail(message: &impl Serialize, tail: Vec<u8>) -> Result<Self, FrameError> {
        Ok(Self { head: serde_json::to_vec(message)?, tail })
    }

    /// The head read as `T`.
    pub fn message<T: DeserializeOwned>(&self) -> Result<T, FrameError> {
        Ok(serde_json::from_slice(&self.head)?)
    }
}

/// Writes `frame`, flushed.
pub async fn write(writer: &mut (impl AsyncWrite + Unpin), frame: &Frame) -> Result<(), FrameError> {
    let lengths = |part: &'static str, bytes: &[u8], longest: usize| {
        if bytes.len() > longest {
            return Err(FrameError::TooLong { part, length: bytes.len() });
        }
        Ok(u32::try_from(bytes.len()).map_err(|_| FrameError::TooLong { part, length: bytes.len() })?.to_be_bytes())
    };
    let mut start = [0u8; 8];
    start[..4].copy_from_slice(&lengths("head", &frame.head, LONGEST_HEAD)?);
    start[4..].copy_from_slice(&lengths("tail", &frame.tail, LONGEST_TAIL)?);
    writer.write_all(&start).await?;
    writer.write_all(&frame.head).await?;
    writer.write_all(&frame.tail).await?;
    writer.flush().await?;
    Ok(())
}

/// Reads the next frame; [`FrameError::Ended`] where the other end closed between frames.
pub async fn read(reader: &mut (impl AsyncRead + Unpin)) -> Result<Frame, FrameError> {
    let mut start = [0u8; 8];
    match reader.read_exact(&mut start).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Err(FrameError::Ended),
        Err(error) => return Err(error.into()),
    }
    let length = |bytes: &[u8]| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let (head, tail) = (length(&start[..4]), length(&start[4..]));
    if head > LONGEST_HEAD {
        return Err(FrameError::TooLong { part: "head", length: head });
    }
    if tail > LONGEST_TAIL {
        return Err(FrameError::TooLong { part: "tail", length: tail });
    }
    let mut frame = Frame { head: vec![0; head], tail: vec![0; tail] };
    reader.read_exact(&mut frame.head).await?;
    reader.read_exact(&mut frame.tail).await?;
    Ok(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_frame_reads_back_as_written_with_its_tail_untouched() {
        let (mut one, mut other) = tokio::io::duplex(1 << 16);
        let tail: Vec<u8> = (0..=255).collect();
        let sent = Frame::with_tail(&serde_json::json!({ "type": "picture" }), tail.clone()).expect("a frame");
        write(&mut one, &sent).await.expect("written");
        write(&mut one, &Frame::of(&serde_json::json!({ "type": "next" })).expect("a frame")).await.expect("written");
        drop(one);
        let first = read(&mut other).await.expect("read");
        assert_eq!(first, sent);
        assert_eq!(first.tail, tail, "the tail's bytes as they were, no base64");
        assert_eq!(read(&mut other).await.expect("read").message::<serde_json::Value>().expect("JSON")["type"], "next");
        assert!(matches!(read(&mut other).await, Err(FrameError::Ended)), "closed between frames: ended");
    }

    #[tokio::test]
    async fn a_frame_longer_than_the_wire_allows_is_refused_unread() {
        let (mut one, mut other) = tokio::io::duplex(64);
        let mut start = [0u8; 8];
        start[..4].copy_from_slice(&((LONGEST_HEAD + 1) as u32).to_be_bytes());
        tokio::io::AsyncWriteExt::write_all(&mut one, &start).await.expect("written");
        assert!(matches!(read(&mut other).await, Err(FrameError::TooLong { part: "head", .. })));
    }

    #[tokio::test]
    async fn a_frame_cut_short_is_a_failure_not_an_end() {
        let (mut one, mut other) = tokio::io::duplex(64);
        let mut start = [0u8; 8];
        start[..4].copy_from_slice(&10u32.to_be_bytes());
        tokio::io::AsyncWriteExt::write_all(&mut one, &start).await.expect("written");
        tokio::io::AsyncWriteExt::write_all(&mut one, b"{\"a\"").await.expect("written");
        drop(one);
        assert!(matches!(read(&mut other).await, Err(FrameError::Io(_))));
    }
}
