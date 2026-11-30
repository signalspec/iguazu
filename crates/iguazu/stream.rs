//! Stream abstraction for storing and reading raw signal data
use std::{any::Any, fmt::Debug, future::poll_fn, sync::Arc, task::{Context, Poll, Waker, ready}};
use once_array::OnceArrayWriter;

use crate::{ElementSize, Idx, io::IoError, storage::block::BlockState, send::{NonWasmSend, NonWasmSync}};

pub trait Stream: NonWasmSend + NonWasmSync + Debug + Any {
    fn desc(&self) -> BlockDesc;

    fn state(&self) -> StreamState;

    fn get_block(&self, block: u64, waker: &Waker) -> BlockState;

    fn iter(self: Arc<Self>) -> Box<dyn StreamIter>;
}

pub type ArcStream = Arc<dyn Stream>;

#[derive(Debug)]
pub enum IterState<'a> {
    /// The data received so far. Polling again may return more contiguous data.
    Partial(&'a [u8]),

    /// The data received in this block. Polling again will not return more data until this amount is consumed.
    ///
    /// If empty, indicates end of stream.
    Complete(&'a [u8]),

    /// An error has occurred.
    Error(IoError),
}

impl<'a> IterState<'a> {
    pub fn complete_block(self) -> Poll<Result<&'a [u8], IoError>> {
        match self {
            IterState::Partial(_) => Poll::Pending,
            IterState::Complete(data) => Poll::Ready(Ok(data)),
            IterState::Error(e) => Poll::Ready(Err(e)),
        }
    }

    pub fn at_least(self, needed_bytes: usize) -> Poll<Result<&'a [u8], IoError>> {
        match self {
            IterState::Partial(data) if data.len() >= needed_bytes => Poll::Ready(Ok(data)),
            IterState::Partial(_) => Poll::Pending,
            IterState::Complete(data) => Poll::Ready(Ok(data)),
            IterState::Error(e) => Poll::Ready(Err(e)),
        }
    }
}

pub trait StreamIter: NonWasmSend {
    /// Get the block descriptor for the stream.
    /// This may differ in block size but not element size from the stream's block descriptor.
    fn desc(&self) -> BlockDesc;

    /// Get the remainder of the currently available block in the stream, or an error.
    ///
    /// If this returns `IterState::Partial`, the implementation arranges for `cx`'s waker to
    /// be notified when more data becomes available.
    ///
    /// The implementation should return a slice that is a multiple of the element size.
    fn poll_next(&mut self, cx: &mut Context) -> IterState<'_>;

    /// Consume `len` elements (not bytes) from the stream.
    fn consume(&mut self, len: usize);
}

impl dyn StreamIter {
    pub async fn read_to_vec(&mut self, len: usize) -> Result<Vec<u8>, Arc<IoError>> {
        let element_size = self.desc().element_size;
        let mut buf = Vec::with_capacity(element_size.bytes_from_elements(len));
        poll_fn(|cx| -> Poll<Result<(), Arc<IoError>>> {
            loop {
                let block = ready!(self.poll_next(cx).complete_block()).map_err(|e| e.clone())?;
                let l = element_size.elements_from_bytes(block.len()).min(len - element_size.elements_from_bytes(buf.len()));
                buf.extend_from_slice(&block[.. element_size.bytes_from_elements(l)]);

                if l > 0 {
                    self.consume(l);
                } else {
                    return Poll::Ready(Ok(()));
                }
            }
        }).await?;
        Ok(buf)
    }
}

/// Description of the layout of each block in a stream.
#[derive(Clone, Copy, Debug)]
pub struct BlockDesc {
    /// Size of each element.
    pub element_size: ElementSize,

    /// Count of elements per full block.
    pub count: usize,
}

impl BlockDesc {
    /// Size of a full block in bytes.
    pub fn size(&self) -> usize {
        self.element_size.bytes_from_elements(self.count)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StreamState {
    pub end: Idx,
    pub streaming: bool,
}

pub trait StreamWriter: Send {
    fn stream(&self) -> ArcStream;

    fn pos(&self) -> Idx;

    /// Get the stream descriptor.
    fn desc(&self) -> BlockDesc;

    /// Access the writable buffer for the current block.
    ///
    /// This can return `Poll::Pending` to apply backpressure, or an error if previous writes
    /// have failed.
    fn poll_buf(&mut self, cx: &mut Context) -> Poll<Result<&mut OnceArrayWriter<u8>, String>>;

    /// Notify readers that data has been written.
    fn commit(&mut self);
}

impl dyn StreamWriter {
    pub fn extend_from_slice<'a>(&'a mut self, mut data: &'a [u8]) -> impl Future<Output = Result<(), String>> + 'a {
        poll_fn(move |cx| {
            while !data.is_empty() {
                let buf = ready!(self.poll_buf(cx))?;
                data = buf.extend_from_slice(data);
            }
            Poll::Ready(Ok(()))
        })
    }
}
