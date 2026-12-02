use std::io;
use std::task::Waker;
use std::sync::Arc;
use std::fmt::Debug;

use ecow::eco_format;
use once_array::OnceArray;

use crate::ElementSize;
use crate::io::{Endian, IoError};
use crate::izs::{BlockIndex, CompressionMethod, IzsFile, StreamMeta};
use crate::storage::{ Pool, block::{ BlockCache, BlockState } };
use crate::stream::{ArcStream, BlockDesc, Stream, StreamIter, StreamState};

pub(crate) struct IzsStream {
    shared: Arc<IzsFile>,
    pool: Arc<Pool>,
    id: u64,

    block_desc: BlockDesc,
    compress: CompressionMethod,
    block_index: BlockIndex,

    /// Number of elements
    pos: u64,

    cache: BlockCache,
}

impl IzsStream {
    pub(crate) fn new(shared: Arc<IzsFile>, pool: Arc<Pool>, s: &StreamMeta, block_index: BlockIndex) -> IzsStream {
        IzsStream {
            shared,
            pool,
            id: s.i_offset,
            block_desc: BlockDesc { element_size: s.element, count: s.block as usize },
            compress: s.compress,
            block_index,
            pos: s.end,
            cache: BlockCache::new(),
        }
    }
}

impl Debug for IzsStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IzsStream")
            .field("file", &self.shared.file().filename())
            .finish()
    }
}

impl Stream for IzsStream {
    fn desc(&self) -> BlockDesc {
        self.block_desc
    }

    fn state(&self) -> StreamState {
        StreamState {
            streaming: false,
            end: self.pos,
        }
    }

    fn get_block(&self, block_i: u64, waker: &Waker) -> BlockState {
        let Some((offset, len)) = self.block_index.get(block_i) else {
            return BlockState::End
        };

        if let Some(block) = self.cache.get(block_i, waker) {
            log::debug!("Block {block_i} of {}:{:x} found in cache", self.shared.file().filename(), self.id);
            return block;
        }

        let block_bytes = self.block_desc.size();
        let element = self.block_desc.element_size;
        let compression = self.compress;
        log::debug!("Loading block {block_i} of {}:{:x} at {} len {}", self.shared.file().filename(), self.id, offset, len);

        let shared = self.shared.clone();
        let task = self.pool.clone().spawn_block_fetch(async move {
            let mut data = shared.read_at(offset, len).await?;

            if data.len() != len {
                return Err(IoError::new(eco_format!("failed to read entire block"), None, Some(io::ErrorKind::UnexpectedEof)));
            }

            fn bswap(data: &mut [u8], element: ElementSize) -> Result<(), IoError> {
                if data.len() != element.round_down_bytes(data.len()) {
                    return Err(IoError::new(eco_format!("decompressed block is {} bytes, not a multiple of element size", data.len()), None, Some(io::ErrorKind::InvalidData)));
                }
                Endian::Little.bswap(element, data);
                Ok(())
            }

            let data = match compression {
                CompressionMethod::None => {
                    bswap(&mut data[..], element)?;
                    data
                }
                CompressionMethod::Zstd => {
                    let mut data = zstd::bulk::decompress(&data, block_bytes)
                        .map_err(|e| IoError::new(eco_format!("failed to decompress block: {e}"), None, Some(e.kind())))?;
                    bswap(&mut data[..], element)?;
                    data
                }
                CompressionMethod::Unknown => {
                    return Err(IoError::new(eco_format!("unknown compression method"), None, Some(io::ErrorKind::InvalidData)));
                }
            };

            Ok(Arc::new(OnceArray::from(data)))
        });

        task.subscribe(waker);
        self.cache.insert_task(block_i, task);
        BlockState::Pending
    }

    fn iter(self: Arc<Self>) -> Box<dyn StreamIter> {
        Box::new(crate::storage::common::CommonStreamIter::new(self as ArcStream))
    }
}
