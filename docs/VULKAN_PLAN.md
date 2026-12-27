# GPU analysis without CUDA: Vulkan plan

This page plans a second GPU backend for `hdr_analyzer_mvp` that is not tied to NVIDIA. Vulkan is a
cross-vendor GPU interface with compute shaders and video decoding. The steps are in
[ROADMAP.md](../ROADMAP.md) "E21: GPU analysis on Vulkan". The CUDA backend it sits beside is
described in [CUDA_PIPELINE.md](CUDA_PIPELINE.md).

## 1. Status

- 2026-12-23 (owner): added to the roadmap. Nothing in this document is implemented.
- Section 4 has two results that were measured. Everything else is a reading of specifications and
  source code, and no hardware GPU has run any of it.

## 2. Scope

In scope: analysis on AMD, Intel and NVIDIA GPUs through one Vulkan compute backend, with frames
decoded on the same GPU. The output must equal the CPU path bit for bit, as CUDA output does today.

Out of scope:

- Hardware decoding for CPU analysis through VAAPI or VideoToolbox. That is roadmap item E5, which
  stays deferred.
- Replacing CUDA. It stays the default on NVIDIA until Vulkan matches it in output and speed.
- macOS. MoltenVK, the Vulkan layer for macOS, documents no video decoding. A Mac would need
  VideoToolbox decoding and a Metal kernel.
- Encoding of any kind.

## 3. What ties the analyzer to NVIDIA

| Part | Today | Vulkan replacement |
|---|---|---|
| Decoding | NVDEC through FFmpeg | FFmpeg's Vulkan decoder: HEVC, AV1, VP9 |
| Reading frames in place | Shared CUDA primary context | One Vulkan device shared with FFmpeg |
| Kernel | `kernels.cu`, embedded as PTX | Compute shader, embedded as SPIR-V |

SPIR-V is Vulkan's compiled shader format. Decoding dominates a run: on the 4K HDR10 episode in
[PERFORMANCE.md](PERFORMANCE.md) it took 127 s and the kernel 35 s. In-place frames therefore matter
more than a faster kernel.

## 4. Bit identity

The CUDA kernel combines only integer counts, fixed-point sums and maxima across threads. Those do
not depend on thread order, so they carry over. The per-pixel f32 arithmetic needs these rules:

- Round to nearest even. The Vulkan specification requires correct rounding for f32 add, subtract
  and multiply, but leaves the direction open. The shader must request `RoundingModeRTE`. The
  backend refuses a device without `shaderRoundingModeRTEFloat32`, which core Vulkan makes optional.
- No fused operations. Every f32 operation carries the `NoContraction` decoration (`precise` in
  GLSL). Without it the driver may reorder operations or fuse a multiply and an add.
- No plain division. Vulkan allows an f32 division to be off by 2.5 units in the last place.
- No reliance on denormals (the smallest f32 values), because a device may flush them to zero.

Most divisions take a 10-bit code (`/ 876`, `/ 896`, `/ 1023`), so a 1,024-entry table built on the
CPU replaces them. The averages in `reduced_set_extrema` divide by 1, 2 or 4, where multiplying by
the reciprocal is exact. That leaves `/ 0.6780` in `pq_rgb`.

Measured 2026-12-23: this replacement uses only add, subtract and multiply. It equals the f32
division for all 1,073,741,824 combinations of 10-bit Y', Cb and Cr. Multiplying by the reciprocal
alone differs on 33.39% of them. The test ran on an x86-64 CPU, not in a shader.

```c
// d = 0.6780f, r = 1.0f / d; dh + dl = d, split like q below. No contraction.
float q = n * r;
float t = q * 4097.0f, qh = t - (t - q), ql = q - qh;
float p = q * d;
float e = ((qh * dh - p) + qh * dl + ql * dh) + ql * dl;  // p + e is q * d exactly
return q + ((n - p) - e) * r;
```

Measured 2026-12-23: Ubuntu 24.04's software Vulkan driver (llvmpipe, Mesa 25.2.8) reports
round-to-even for f32, 64-bit integers and 32,768 bytes of shared memory. It needs no GPU, so
hosted CI can compare CPU and Vulkan output. CI cannot do that for CUDA.

## 5. Device limits that change the kernel

- Shared memory. The kernel's four histograms take 21,628 bytes per block. Core Vulkan guarantees
  16,384 bytes, exactly the size of the 4,096-bin PQ histogram. The backend needs a fallback for
  small devices or a stated minimum.
- Subgroup size. The CUDA kernel assumes 32 threads per warp. A Vulkan subgroup varies by device
  (8 on llvmpipe), so the reductions must use subgroup operations of any size.
- 64-bit sums. 64-bit integers and their atomics are optional. A carry over two 32-bit words avoids
  the atomics.

## 6. Decoded frames in place

FFmpeg accepts an application's own Vulkan 1.3 device (`AVVulkanDeviceContext`), so decoder and
kernel can share one. Each decoded image carries a timeline semaphore, a counter that orders GPU
work. The kernel must wait on its value and signal the next one. FFmpeg can also map VAAPI frames
into Vulkan, the fallback on Linux where a driver decodes through VAAPI only.

Open questions:

- Where E21.2 runs. The owner has no AMD or Intel GPU (2026-12-23) and Modal rents only NVIDIA. It
  needs a rented host of another kind or a tester. This is decided after E21.1.
- How reliable 10-bit HEVC decoding is in the AMD and Intel drivers, on Linux and on Windows. Intel's
  Linux driver reportedly needed an H.265 fix as late as Mesa 26.3.
- Whether a Modal container exposes Vulkan and Vulkan decoding on its NVIDIA GPUs. If it does, it
  gives a first hardware check, but not one of another vendor.
- Which failures need the rule that CUDA has: a failed GPU call stops the run.

## 7. Contracts a finished backend touches

- `hdr_analyzer_mvp --version` names `+cuda`, and mkvdovi reads it. Vulkan needs its own marker.
- `--hwaccel vulkan`, `--require-gpu` and mkvdovi's `--hwaccel auto` need defined behaviour.
- `kernels.cu` and the shader mirror the same CPU code, so a change to one changes all three.

## 8. Alternatives considered

| Option | Why not now |
|---|---|
| [VectorWare's Rust on the GPU](https://www.vectorware.com/blog/beating-cuda-with-ordinary-rust/) | NVIDIA only; no released compiler found |
| WebGPU (WGSL) | No rounding mode; an implementation may fuse and reorder |
| [CubeCL](https://github.com/tracel-ai/cubecl) | Alpha; no documented import of decoder frames |
| [rust-gpu](https://github.com/Rust-GPU/rust-gpu) | Nightly Rust; no `NoContraction` in its source |

One Rust source for CPU and GPU would end the hand-kept mirror. Look at VectorWare and CubeCL again
when E21.1 closes.

## 9. Sources (read 2026-12-23)

- Vulkan f32 precision and `NoContraction`:
  <https://github.com/KhronosGroup/Vulkan-Docs/blob/main/appendices/spirvenv.adoc>
- Vulkan required limits: <https://github.com/KhronosGroup/Vulkan-Docs/blob/main/chapters/limits.adoc>
- WGSL floating-point rules: <https://www.w3.org/TR/WGSL/#floating-point-evaluation>
- FFmpeg's Vulkan device and frame contract:
  <https://github.com/FFmpeg/FFmpeg/blob/master/libavutil/hwcontext_vulkan.h>
- Intel's H.265 decoding fix: <https://phoronix.com/news/Intel-ANV-HuC-H265-Vulkan-Video>
- MoltenVK user guide:
  <https://github.com/KhronosGroup/MoltenVK/blob/main/Docs/MoltenVK_Runtime_UserGuide.md>
