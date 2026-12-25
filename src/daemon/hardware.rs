//! Per-load device selection. Only devices usable by this binary are candidates.
use crate::sys;
use std::ffi::{CStr, CString};

pub const AUTO_GPU_LAYERS: i32 = -2;
const MIB: u64 = 1024 * 1024;

pub const fn default_layers() -> i32 {
    if cfg!(windows) {
        AUTO_GPU_LAYERS
    } else {
        crate::default_gpu_layers()
    }
}

pub fn default_threads() -> i32 {
    if cfg!(windows) {
        desktop_threads(num_cpus::get_physical(), num_cpus::get())
    } else {
        (num_cpus::get() / 2).max(1) as i32
    }
}

fn desktop_threads(physical: usize, logical: usize) -> i32 {
    let cores = physical.min(logical).max(1);
    // Leave some CPU time for the desktop and backend workers.
    (cores - cores.div_ceil(4)).max(1) as i32
}

#[derive(Debug, serde::Serialize)]
pub struct Gpu {
    pub index: usize,
    pub backend: String,
    pub name: String,
    pub integrated: bool,
    pub free_bytes: u64,
    pub total_bytes: u64,
}

pub fn gpus() -> Vec<Gpu> {
    crate::backend_init();
    registered_gpus()
}

pub(crate) fn registered_gpus() -> Vec<Gpu> {
    // SAFETY: ggml owns the registered devices and their name strings. Only
    // query in-range indices and return owned copies, never native handles.
    unsafe {
        (0..sys::ggml_backend_dev_count())
            .filter_map(|index| {
                let dev = sys::ggml_backend_dev_get(index);
                if dev.is_null() {
                    return None;
                }
                let integrated = match sys::ggml_backend_dev_type(dev) {
                    1 => false, // GGML_BACKEND_DEVICE_TYPE_GPU
                    2 => true,  // GGML_BACKEND_DEVICE_TYPE_IGPU
                    _ => return None,
                };
                let mut free = 0;
                let mut total = 0;
                sys::ggml_backend_dev_memory(dev, &mut free, &mut total);
                let string = |p: *const std::ffi::c_char| {
                    if p.is_null() {
                        String::new()
                    } else {
                        CStr::from_ptr(p).to_string_lossy().into_owned()
                    }
                };
                Some(Gpu {
                    index,
                    backend: string(sys::ggml_backend_dev_name(dev)),
                    name: string(sys::ggml_backend_dev_description(dev)),
                    integrated,
                    free_bytes: free.min(total) as u64,
                    total_bytes: total as u64,
                })
            })
            .collect()
    }
}

struct Shape {
    weights: u64,
    layers: u64,
    kv_per_token_per_layer: u64,
}

impl Shape {
    fn read(path: &str) -> Option<Self> {
        let path = CString::new(path).ok()?;
        // SAFETY: use llama.cpp's metadata-only allocation mode. The model
        // belongs to this call and is released before doing any arithmetic.
        let (weights, layers, width, heads, kv_heads) = unsafe {
            let mut params = sys::llama_model_default_params();
            params.no_alloc = true;
            params.load_mode = sys::llama_load_mode::LLAMA_LOAD_MODE_NONE;
            params.n_gpu_layers = 0;
            let model = sys::llama_model_load_from_file(path.as_ptr(), params);
            if model.is_null() {
                return None;
            }
            let values = (
                sys::llama_model_size(model),
                sys::llama_model_n_layer(model),
                sys::llama_model_n_embd(model),
                sys::llama_model_n_head(model),
                sys::llama_model_n_head_kv(model),
            );
            sys::llama_model_free(model);
            values
        };
        if weights == 0 || layers <= 0 || width <= 0 || heads <= 0 || kv_heads <= 0 {
            return None;
        }
        Some(Self {
            weights,
            layers: layers as u64,
            // Estimate two FP16 vectors per KV head. Nonstandard architectures
            // can differ, so leave headroom and retain the CPU retry.
            kv_per_token_per_layer: (width as u64)
                .div_ceil(heads as u64)
                .saturating_mul(kv_heads as u64)
                .saturating_mul(4),
        })
    }

    fn fit(&self, free: u64, ctx: u32, pool: usize) -> i32 {
        if ctx == 0 {
            return 0;
        }
        let contexts = pool.max(1) as u64;
        let budget = free
            .saturating_sub((free / 5).max(512 * MIB))
            .saturating_sub(contexts.saturating_mul(256 * MIB));
        let kv = self
            .kv_per_token_per_layer
            .saturating_mul(ctx as u64)
            .saturating_mul(contexts);
        let per_layer = self.weights.div_ceil(self.layers).saturating_add(kv);
        let layers = budget / per_layer;
        if layers >= self.layers {
            (self.layers + 1).min(i32::MAX as u64) as i32
        } else {
            layers as i32
        }
    }
}

pub(crate) fn select(path: &str, ctx: u32, pool: usize) -> Option<(Gpu, i32)> {
    let devices = gpus();
    if devices.is_empty() {
        return None;
    }
    let shape = Shape::read(path)?;
    let ram = crate::memory_monitor::get_system_memory()
        .map(|(used, total)| total.saturating_sub(used))
        .unwrap_or(0);
    choose_device(devices, &shape, ram, ctx, pool)
}

fn choose_device(
    devices: Vec<Gpu>,
    shape: &Shape,
    ram: u64,
    ctx: u32,
    pool: usize,
) -> Option<(Gpu, i32)> {
    devices
        .into_iter()
        .filter_map(|gpu| {
            let available = if gpu.integrated {
                gpu.free_bytes.min(ram / 2)
            } else {
                gpu.free_bytes
            };
            let layers = shape.fit(available, ctx, pool);
            (layers > 0).then_some((gpu, layers))
        })
        .max_by_key(|(gpu, layers)| (!gpu.integrated, *layers, gpu.free_bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_model_without_loading_weights() {
        let Ok(path) = std::env::var("MULLAMA_TEST_MODEL") else {
            return;
        };
        crate::backend_init();
        let shape = Shape::read(&path).expect("expected a transformer GGUF");
        assert!(shape.weights > 0);
        assert!(shape.layers > 0);
        assert!(shape.kv_per_token_per_layer > 0);
    }

    #[test]
    fn threads_respect_cpu_limits() {
        assert_eq!(desktop_threads(6, 12), 4);
        assert_eq!(desktop_threads(16, 4), 3);
        assert_eq!(desktop_threads(1, 1), 1);
    }

    #[test]
    fn selection_accounts_for_shared_memory_and_device_availability() {
        let shape = Shape {
            weights: 128 * MIB,
            layers: 30,
            kv_per_token_per_layer: 768,
        };
        let device = |index, integrated, free_bytes| Gpu {
            index,
            integrated,
            free_bytes,
            total_bytes: 4096 * MIB,
            name: String::new(),
            backend: String::new(),
        };
        let devices = || vec![device(0, true, 4096 * MIB), device(1, false, 2048 * MIB)];
        let (gpu, layers) = choose_device(devices(), &shape, 8192 * MIB, 4096, 1).unwrap();
        assert_eq!((gpu.index, layers), (1, 31));
        assert!(choose_device(
            vec![device(0, true, 4096 * MIB)],
            &shape,
            512 * MIB,
            4096,
            1
        )
        .is_none());
        assert!(choose_device(vec![], &shape, 8192 * MIB, 4096, 1).is_none());
    }
    #[test]
    fn layers_follow_memory_and_context_budget() {
        let shape = Shape {
            weights: 2048 * MIB,
            layers: 32,
            kv_per_token_per_layer: 4096,
        };
        assert_eq!(shape.fit(0, 4096, 1), 0);
        assert_eq!(shape.fit(4096 * MIB, 4096, 1), 33);
        assert!((1..32).contains(&shape.fit(2048 * MIB, 4096, 1)));
        assert!(shape.fit(4096 * MIB, 4096, 4) < 32);
        assert_eq!(shape.fit(4096 * MIB, u32::MAX, usize::MAX), 0);
    }
}
