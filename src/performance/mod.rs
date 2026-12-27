//! 性能工具层：内存复用与并行批处理辅助设施。
//!
//! 面向几何计算、渲染等热路径的小工具：
//! - [`memory`]：线性分配器 [`SimpleArena`](memory::SimpleArena) 与对象池 [`ObjectPool`](memory::ObjectPool)，减少重复分配；
//! - [`parallel`]：多线程批处理器 [`ParallelBatcher`](parallel::ParallelBatcher) 与线程数查询 [`num_threads`](parallel::num_threads)；
//!   只使用标准库线程（`std::thread::scope`），结果顺序与输入严格一致，可用 `CADRS_THREADS` 控制线程数。

/// 内存管理：线性分配器与对象池。
pub mod memory;
/// 并行批处理：把长序列切块后交给多个工作线程并行处理。
pub mod parallel;