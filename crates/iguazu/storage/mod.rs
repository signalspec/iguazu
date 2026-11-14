//! Data storage and access backends.
pub use async_executor::Task;

pub(crate) mod common;
pub mod block;

use block::{BlockState, BlockTask, CachePool};
use ecow::eco_format;

use std::{future::{Future, poll_fn}, sync::{Arc, Mutex, Weak}, task::{Poll, ready}};
use once_array::OnceArray;

mod in_memory;
pub use in_memory::{ MemoryStorage, MemoryStream, MemoryStreamWriter };

mod raw;
pub use raw::{ RawFileStream, FileStreamIter as RawFileIter, RawFileOpts };

use crate::{send::{Executor, NonWasmSend}, stream::{ArcStream, StreamIter}};
use crate::{ElementSize, io::IoError, stream::{StreamWriter}};

#[cfg(feature = "izs")]
pub mod izs;

#[cfg(feature = "srzip")]
pub mod srzip;

/// A storage backend that can create writable streams
pub trait Storage: Send + Sync {
    fn create_stream(&self, element_type: ElementSize) -> Box<dyn StreamWriter>;
}

impl dyn Storage {
    pub fn copy_stream<S: StreamIter + 'static>(&self, mut src: S) -> (ArcStream, impl Future<Output = Result<(), IoError>> + use<S>) {
        let element_size = src.desc().element_size;
        let mut dst = self.create_stream(element_size);
        let stream = dst.stream();
        (stream, poll_fn(move |cx| {
            loop {
                let data_in = ready!(src.poll_next(cx).at_least(1))?;
                if data_in.is_empty() {
                    return Poll::Ready(Ok(()));
                }
                let data_out = ready!(dst.poll_buf(cx)).map_err(|e| IoError::new(eco_format!("failed to write stream: {e}"), None, None))?;
                let len = data_in.len().min(data_out.remaining_capacity());
                let remainder = data_out.extend_from_slice(&data_in[..len]);
                debug_assert!(remainder.is_empty());
                src.consume(element_size.elements_from_bytes(len));
                dst.commit();
            }
        }))
    }
}

pub struct Pool {
    cache: Mutex<CachePool>,
    pub executor: Arc<Executor<'static>>,
}

impl Pool {
    pub fn new(executor: Arc<Executor<'static>>, cache_limit: usize) -> Self {
        Pool { cache: Mutex::new(CachePool::new(cache_limit)), executor }
    }

    pub fn stats(&self) -> PoolStats {
        let cache = self.cache.lock().unwrap();
        PoolStats {
            cache_limit: cache.limit(),
            cache_usage: cache.total(),
        }
    }

    pub fn spawn_block_fetch(self: Arc<Self>, fut: impl Future<Output = Result<Arc<OnceArray<u8>>, IoError>> + NonWasmSend + 'static) -> Arc<BlockTask> {
        Arc::new_cyclic(move |t: &Weak<BlockTask>| {
            let t = t.clone();
            BlockTask::new(self.executor.clone().spawn(async move {
                let block = fut.await;
                if let Some(t) = t.upgrade() {
                    if let Ok(block) = &block {
                        self.cache.lock().unwrap().insert(block.clone());
                    }
                    t.complete(block.map_err(Arc::new));
                }
            }))
        })
    }
}

pub struct PoolStats {
    pub cache_limit: usize,
    pub cache_usage: usize,
}
