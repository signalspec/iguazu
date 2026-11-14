use std::sync::Arc;
use async_executor::Task;

use crate::{io::ReadableFile, schema::{Entity, EntitySchema, EntityStream, json_virtual::{InlineData, StreamRef}}, storage::{ RawFileOpts, RawFileStream, MemoryStream, Pool, Storage }, stream::ArcStream, summary::StoredSummaryMap, send::BoxFuture};

use crate::config::Configurable;
use super::{ImportError, Importer};

/// Importer for a JSON file that references other files on disk.
pub struct VirtualImporter {
    file: Arc<dyn ReadableFile>,
}

impl VirtualImporter {
    pub fn new(file: Arc<dyn ReadableFile>) -> Self {
        Self { file }
    }
}

impl Configurable for VirtualImporter {}

impl Importer for VirtualImporter {
    fn load_schema(&self) -> BoxFuture<'static, Result<EntitySchema, ImportError>> {
        let file = self.file.clone();
        Box::pin(async move {
            load(file).await.map(|schema| schema.schema())
        })
    }

    fn import(&self, _schema: Option<EntitySchema>, _storage: &Arc<dyn Storage>, pool: Arc<Pool>) -> BoxFuture<'static, Result<(EntityStream, Task<Result<(), ImportError>>), ImportError>> {
        let file = self.file.clone();
        Box::pin(async move {
            let schema = load(file.clone()).await?;
            let entity = schema.try_map_data_async(&|s| pool.executor.spawn(create_stream(file.clone(), pool.clone(), s.clone()))).await?;
            Ok((entity, pool.executor.spawn(async move { Ok(()) })))
        })
    }

    fn file(&self) -> &Arc<dyn ReadableFile> {
        &self.file
    }
}

async fn load(file: Arc<dyn ReadableFile>) -> Result<Entity<StreamRef, StoredSummaryMap<StreamRef>>, ImportError> {
    let data = file.read_all(1024 * 1024 * 16).await?;
    serde_json::from_slice::<Entity<StreamRef, StoredSummaryMap<StreamRef>>>(&data).map_err(|e| ImportError::InvalidFile(e.to_string()))
}

async fn create_stream(src_file: Arc<dyn ReadableFile>, pool: Arc<Pool>, stream: StreamRef) -> Result<ArcStream, ImportError> {
    match stream {
        StreamRef::FlatFile { ref file_name, element_size, offset, count, endian } => {
            let file = src_file.relative(file_name).await?;
            let opts = RawFileOpts { element_size, offset, count, endian, ..RawFileOpts::default() };
            Ok(Arc::new(RawFileStream::new(file, pool, &opts).await?) as ArcStream)
        }
        StreamRef::Inline(data) => {
            Ok(match data {
                InlineData::F32(data) => MemoryStream::new(&data),
                InlineData::F64(data) => MemoryStream::new(&data),
                InlineData::U8(data) => MemoryStream::new(&data),
                InlineData::U16(data) => MemoryStream::new(&data),
                InlineData::U32(data) => MemoryStream::new(&data),
                InlineData::U64(data) => MemoryStream::new(&data),
            } as ArcStream)
        }
    }
}
