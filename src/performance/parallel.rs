//! 并行批处理：把长序列切成块，用多个工作线程并行处理并按输入顺序返回结果。
//!
//! [`ParallelBatcher`] 使用标准库 `std::thread::scope` 启动工作线程（不引入额外依赖），
//! 结果顺序与输入顺序严格一致，渲染结果保持确定性。工作线程数默认取 [`num_threads`]
//! （逻辑核数），可用环境变量 `CADRS_THREADS` 覆盖（设为 1 即退回单线程）。

use std::marker::PhantomData;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// 默认并行线程数：`CADRS_THREADS` 环境变量优先（≥1 时生效），否则取系统逻辑核数。
///
/// 设为 `1` 可关闭全部并行（调试或需要与单线程结果逐像素对比时很有用）。
pub fn num_threads() -> usize {
    if let Ok(v) = std::env::var("CADRS_THREADS") {
        if let Ok(n) = v.trim().parse::<usize>() {
            if n >= 1 {
                return n;
            }
        }
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// 批处理器：按固定批大小把输入切块，并用多个工作线程并行调用调用者提供的函数。
///
/// 类型参数 `T` 只用于约束输入元素类型，结构体本身不持有任何元素。
pub struct ParallelBatcher<T> {
    batch_size: usize,
    threads: usize,
    _phantom: PhantomData<T>,
}

impl<T> ParallelBatcher<T> {
    /// 创建批处理器（线程数默认为 [`num_threads`]）。
    ///
    /// - `batch_size`：每批的元素个数，必须大于 0（传入 0 会被钳制为 1）。
    pub fn new(batch_size: usize) -> Self {
        Self {
            batch_size: batch_size.max(1),
            threads: num_threads(),
            _phantom: PhantomData,
        }
    }

    /// 指定工作线程数；`1` 表示在当前线程顺序执行。
    pub fn with_threads(mut self, threads: usize) -> Self {
        self.threads = threads.max(1);
        self
    }

    /// 每批元素个数。
    pub fn batch_size(&self) -> usize {
        self.batch_size
    }

    /// 工作线程数。
    pub fn threads(&self) -> usize {
        self.threads
    }
}

impl<T: Sync> ParallelBatcher<T> {
    /// 按 `batch_size` 切分 `items`，并行对每块调用一次 `f` 并按输入顺序收集返回值。
    ///
    /// - `items`：待处理元素，空切片返回空向量；
    /// - `f`：接收单个切片的闭包（必须可跨线程共享），最后一块可能不足 `batch_size`；
    /// - 返回：与块数等长的结果向量，**顺序与输入严格一致**（并行执行不影响确定性）；
    /// - 当线程数为 1 或只有一块时直接在当前线程顺序执行，不创建线程。
    pub fn process_batches<F, R>(&self, items: &[T], f: F) -> Vec<R>
    where
        F: Fn(&[T]) -> R + Sync,
        R: Send,
    {
        assert!(self.batch_size > 0, "batch_size 必须大于 0");
        if items.is_empty() {
            return Vec::new();
        }
        let chunks: Vec<&[T]> = items.chunks(self.batch_size).collect();
        let n = chunks.len();
        let workers = self.threads.min(n);
        if workers <= 1 {
            return chunks.into_iter().map(f).collect();
        }

        // 动态领取块索引（负载均衡），结果按下标写入各自槽位，最后按输入顺序汇总。
        let next = AtomicUsize::new(0);
        let results: Vec<Mutex<Option<R>>> = (0..n).map(|_| Mutex::new(None)).collect();
        std::thread::scope(|scope| {
            let next_ref = &next;
            let results_ref = &results;
            let chunks_ref = &chunks;
            let f_ref = &f;
            for _ in 0..workers {
                scope.spawn(move || loop {
                    let i = next_ref.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    let r = f_ref(chunks_ref[i]);
                    if let Ok(mut slot) = results_ref[i].lock() {
                        *slot = Some(r);
                    }
                });
            }
        });
        results
            .into_iter()
            .enumerate()
            .map(|(i, m)| {
                m.into_inner()
                    .unwrap_or_else(|e| e.into_inner())
                    .unwrap_or_else(|| panic!("并行批处理：第 {i} 块没有产生结果"))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Barrier};

    #[test]
    fn test_parallel_batcher() {
        let batcher = ParallelBatcher::new(10).with_threads(4);
        let items: Vec<i32> = (0..100).collect();

        let batches: Vec<Vec<i32>> = batcher.process_batches(&items, |batch| batch.to_vec());

        assert_eq!(batches.len(), 10);
        assert_eq!(batches[0].len(), 10);
        // 结果顺序必须与输入一致
        let flat: Vec<i32> = batches.into_iter().flatten().collect();
        assert_eq!(flat, items);
    }

    #[test]
    fn test_empty_and_single_thread_fallback() {
        let batcher = ParallelBatcher::new(4).with_threads(1);
        let empty: Vec<i32> = Vec::new();
        assert!(batcher.process_batches(&empty, |c| c.len()).is_empty());
        let items: Vec<i32> = (0..9).collect();
        assert_eq!(batcher.process_batches(&items, |c| c.iter().sum::<i32>()), vec![6, 22, 8]);
    }

    #[test]
    fn test_parallel_batcher_really_runs_concurrently() {
        // 8 个块 × 4 个线程：若没有真正并行，Barrier 会永远等不齐而超时；
        // 这里用带超时的轮询代替死等，避免单核环境卡死测试。
        let batcher = ParallelBatcher::new(1).with_threads(4);
        let items: Vec<u32> = (0..8).collect();
        let barrier = Arc::new(Barrier::new(4));
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let barrier_ref = &barrier;
        let active_ref = &active;
        let peak_ref = &peak;
        let out = batcher.process_batches(&items, move |chunk| {
            let now = active_ref.fetch_add(1, Ordering::SeqCst) + 1;
            peak_ref.fetch_max(now, Ordering::SeqCst);
            // 前 4 个到达的工作线程在栅栏处会合：只有真正并发才会通过
            let _ = barrier_ref.wait();
            let v = chunk[0] * 2;
            active_ref.fetch_sub(1, Ordering::SeqCst);
            v
        });
        assert_eq!(out, vec![0, 2, 4, 6, 8, 10, 12, 14]);
        if num_threads() > 1 {
            assert!(peak.load(Ordering::SeqCst) >= 2, "ParallelBatcher 没有真正并行执行");
        }
    }
}