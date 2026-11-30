use std::{cell::RefCell, marker::PhantomData};

use crate::{schema::EntityStream, stream::{ArcStream, BlockDesc, StreamState}, Element, ElementSize, Idx, IdxRange};

use super::{BlockView, ViewManager};

#[derive(Clone)]
pub struct IntView<'a> {
    view: &'a BlockView,
    desc: BlockDesc,
    state: StreamState,
    cache: RefCell<(u64, &'a [u8])>,
}

impl<'a> IntView<'a> {
    pub fn new_from_stream(vm: &'a ViewManager, stream: &ArcStream) -> Self {
        let view = vm.stream(stream);
        let desc = stream.desc();
        let state = stream.state();
        let cache = RefCell::new((u64::MAX, &[][..]));
        IntView { view, desc, state, cache }
    }

    pub fn new(vm: &'a ViewManager, entity: &EntityStream) -> Option<Self> {
        let stream = entity.data()?;
        Some(Self::new_from_stream(vm, stream))
    }

    pub fn desc(&self) -> &BlockDesc {
        &self.desc
    }

    pub fn state(&self) -> StreamState {
        self.state
    }

    pub fn len(&self) -> Idx {
        self.state().end
    }

    pub fn bounds(&self) -> IdxRange {
        IdxRange { min: 0, max: self.state().end }
    }

    pub fn block(&self, block: u64) -> &'a [u8] {
        let mut cache = self.cache.borrow_mut();

        if cache.0 != block {
            cache.0 = block;
            cache.1 = self.view.get_block(block);
        }

        cache.1
    }

    pub fn get_u64(&self, idx: Idx) -> Option<u64> {
        let block = idx / self.desc.count as Idx;
        let pos = idx % self.desc.count as Idx;
        let byte_pos = self.desc.element_size.bytes_from_elements(pos as usize);

        let block = self.block(block);
        Some(match self.desc.element_size {
            ElementSize::U8 => *(block.get(byte_pos)?) as u64,
            ElementSize::U16 => u16::from_ne_bytes(block.get(byte_pos..byte_pos + 2)?.try_into().unwrap()) as u64,
            ElementSize::U32 => u32::from_ne_bytes(block.get(byte_pos..byte_pos + 4)?.try_into().unwrap()) as u64,
            ElementSize::U64 => u64::from_ne_bytes(block.get(byte_pos..byte_pos + 8)?.try_into().unwrap()),
        })
    }

    pub fn iter_u64(&self, range: IdxRange) -> impl Iterator<Item = Option<u64>> {
        (range.min..range.max).map(|i| self.get_u64(i))
    }

    pub fn next_block_index(&self, i: Idx) -> Idx {
        let block = i / self.desc.count as Idx;
        (block + 1) * self.desc.count as Idx
    }

    pub fn loaded_chunks<'v, T: Element>(&'v self, range: IdxRange) -> LoadedChunkIter<'v, 'a, T> {
        LoadedChunkIter::new(self, range)
    }
}


pub struct LoadedChunkIter<'v, 'a, T> {
    view: &'v IntView<'a>,
    block: u64,
    pos: usize,
    remaining: u64,
    dtype: PhantomData<T>,
}


impl<'v, 'a, T: Element> LoadedChunkIter<'v, 'a, T> {
    fn new(view: &'v IntView<'a>, range: IdxRange) -> Self {
        assert_eq!(view.desc.element_size, T::ELEMENT_SIZE, "Element type mismatch in ChunkIter");
        let elem_per_block = view.desc.count as u64;
        let block = range.min / elem_per_block;
        let pos = (range.min % elem_per_block) as usize;
        let remaining = range.len();
        LoadedChunkIter { view, block, pos, remaining, dtype: PhantomData }
    }
}

impl<'v, 'a, T: Element> Iterator for LoadedChunkIter<'v, 'a, T> {
    type Item = &'a [T];

    fn next(&mut self) -> Option<Self::Item> {
        if self.remaining == 0 {
            return None;
        }

        let data = bytemuck::cast_slice::<u8, T>(self.view.block(self.block));
        let is_fully_loaded = data.len() == self.view.desc.count;

        if data.len() <= self.pos {
            return None;
        }

        let data = &data[self.pos..];
        let data = &data[..self.remaining.min(data.len() as u64) as usize];

        if is_fully_loaded {
            self.block += 1;
            self.pos = 0;
            self.remaining -= data.len() as u64;
        } else {
            self.remaining = 0;
        }

        Some(data)
    }
}
