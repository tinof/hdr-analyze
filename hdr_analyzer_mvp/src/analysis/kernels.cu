// HDR frame analysis kernels: `compose_chroma` (HLG only) composes the chroma of the Dolby
// Vision Profile 8.4 decode at chroma resolution, then `analyze_frame` analyzes every sample;
// `reduced_set_extrema` (end of file) runs only for --peak-estimator st2094-10.
//
// One result buffer, cleared by one memset and downloaded by one copy.
// u32 words:
//   [0, 256)          v5 luminance histogram (binned via luminance_bin_lut)
//   [256, 287)        hue histogram (31 bins over the full hue circle)
//   [287, 287+4096)   4096-bin PQ histogram in the selected peak domain
//   [4383]            max luma PQ observed (f32 bit pattern)
//   [4384]            max max-RGB PQ observed (f32 bit pattern)
//   [4385]            padding, so the u64 sums are 8-byte aligned
// u64 words from u32 word SUMS_WORD (4386):
//   [0] sum of luma PQ, fixed point * 2^32
//   [1] sum of max-RGB PQ, fixed point * 2^32
//   [2] analyzed pixel count
//   [3] PQ path only (0 for HLG): sum of linear-light luminance, fixed point * 2^32
//       (`pixel_light`, frame/light.rs)
// u32 words from DIFF_WORD (SUMS_WORD + 8), filled only when grain_stats is set:
//   [band * DIFF_BINS + diff]  cross-quad difference histogram of the grain-robust peak
//                              estimator, DIFF_BANDS x DIFF_BINS counts (see frame.rs)
//
// Only integer counts, u64 fixed-point sums and non-negative f32 bit-pattern maxima are
// combined across threads, and all of them are order-independent, so the launch shape
// (grid-stride loop, warp reductions) never changes the result.
// dovi_params layout (f32 words), built by gpu.rs `build_dovi84_params` from
// analysis::hlg::Dovi84Decoder; used only when dovi84_rgb is set (HLG input):
//   [0, 1024)       luma term per 10-bit code, coef0 * (Y' - offset0), unclamped
//   DOVI_MMR_CB     Cb MMR: constant, then coef[order][term] (3 orders x 7 terms)
//   DOVI_MMR_CR     Cr MMR, same layout
//   DOVI_YCC        ycc_to_rgb chroma columns: R<-Cb, R<-Cr, G<-Cb, G<-Cr, B<-Cb, B<-Cr
//   DOVI_CHROMA_OFFSET  Cb, Cr offsets
//   DOVI_CHROMA_CLAMP   reshaped chroma lo, hi
//   DOVI_SOURCE_RANGE   max-RGB lo, hi (source_min_pq, source_max_pq) / 4095
#define DOVI_MMR_TERMS 7
#define DOVI_MMR_ORDERS 3
#define DOVI_MMR_WORDS (1 + DOVI_MMR_ORDERS * DOVI_MMR_TERMS)
#define DOVI_MMR_CB 1024
#define DOVI_MMR_CR (DOVI_MMR_CB + DOVI_MMR_WORDS)
#define DOVI_YCC (DOVI_MMR_CR + DOVI_MMR_WORDS)
#define DOVI_CHROMA_OFFSET (DOVI_YCC + 6)
#define DOVI_CHROMA_CLAMP (DOVI_CHROMA_OFFSET + 2)
#define DOVI_SOURCE_RANGE (DOVI_CHROMA_CLAMP + 2)
#define LUM_BINS 256
#define HUE_BINS 31
#define PQ_BINS 4096
#define PQ_HIST_BASE (LUM_BINS + HUE_BINS)
#define MAX_LUMA_WORD (PQ_HIST_BASE + PQ_BINS)
#define MAX_RGB_WORD (MAX_LUMA_WORD + 1)
#define SUMS_WORD (MAX_RGB_WORD + 2)
#define DIFF_BANDS 16
#define DIFF_BINS 64
#define DIFF_WORDS (DIFF_BANDS * DIFF_BINS)
#define DIFF_WORD (SUMS_WORD + 8)
// gpu.rs reads the same layout (DIFF_WORD, RESULT_WORDS).
static_assert(SUMS_WORD == 4386 && DIFF_WORD == 4394 && DIFF_WORD + DIFF_WORDS == 5418,
    "result buffer layout differs from gpu.rs");
// 2^32 as f32. x * 2^32 is an exact exponent shift for finite x in [0, 1], so truncating
// it with __float2ull_rz equals the former (unsigned long long)((double)x * 2^32).
#define FIXED_POINT_SCALE 4294967296.0f
#define FULL_WARP 0xffffffffu

__device__ __forceinline__ unsigned long long fixed_point(float x) {
    return __float2ull_rz(__fmul_rn(x, FIXED_POINT_SCALE));
}

__device__ __forceinline__ unsigned long long warp_sum_u64(unsigned long long value) {
    for (int offset = 16; offset > 0; offset >>= 1) {
        value += __shfl_xor_sync(FULL_WARP, value, offset);
    }
    return value;
}

__device__ __forceinline__ unsigned int warp_sum_u32(unsigned int value) {
    for (int offset = 16; offset > 0; offset >>= 1) {
        value += __shfl_xor_sync(FULL_WARP, value, offset);
    }
    return value;
}

__device__ __forceinline__ unsigned int warp_max_u32(unsigned int value) {
    for (int offset = 16; offset > 0; offset >>= 1) {
        value = max(value, __shfl_xor_sync(FULL_WARP, value, offset));
    }
    return value;
}

// One chroma component through its single-piece MMR curve. Mirrors
// Dovi84Decoder::reshape_chroma operation for operation; the _rn intrinsics keep
// NVRTC from contracting multiply-adds into FMAs, so results match the CPU bit for bit.
__device__ float dovi84_reshape_chroma(
    const float* mmr,
    const float* chroma_clamp,
    float y,
    float u,
    float v
) {
    const float yu = __fmul_rn(y, u);
    const float yv = __fmul_rn(y, v);
    const float uv = __fmul_rn(u, v);
    const float yuv = __fmul_rn(yu, v);
    const float x[DOVI_MMR_TERMS] = {y, u, v, yu, yv, uv, yuv};
    float s = mmr[0];
    for (int order = 0; order < DOVI_MMR_ORDERS; order++) {
        for (int term = 0; term < DOVI_MMR_TERMS; term++) {
            float p = x[term];
            if (order >= 1) {
                p = __fmul_rn(x[term], x[term]);
            }
            if (order == 2) {
                p = __fmul_rn(p, x[term]);
            }
            s = __fadd_rn(s, __fmul_rn(mmr[1 + order * DOVI_MMR_TERMS + term], p));
        }
    }
    return fminf(fmaxf(s, chroma_clamp[0]), chroma_clamp[1]);
}

// max(R', G', B') in PQ of the Dolby Vision Profile 8.4 decode for one luma code and the
// composed chroma at its position; mirrors Dovi84Decoder::max_rgb_pq_composed.
__device__ float dovi84_max_rgb_composed(
    const float* params,
    unsigned int y_code,
    float composed_cb,
    float composed_cr
) {
    const float cb = __fsub_rn(composed_cb, params[DOVI_CHROMA_OFFSET]);
    const float cr = __fsub_rn(composed_cr, params[DOVI_CHROMA_OFFSET + 1]);
    const float luma = params[y_code];
    const float* m = params + DOVI_YCC;
    const float red = __fadd_rn(__fadd_rn(luma, __fmul_rn(m[0], cb)), __fmul_rn(m[1], cr));
    const float green = __fadd_rn(__fadd_rn(luma, __fmul_rn(m[2], cb)), __fmul_rn(m[3], cr));
    const float blue = __fadd_rn(__fadd_rn(luma, __fmul_rn(m[4], cb)), __fmul_rn(m[5], cr));
    const float peak = fmaxf(fmaxf(red, green), blue);
    return fminf(fmaxf(peak, params[DOVI_SOURCE_RANGE]), params[DOVI_SOURCE_RANGE + 1]);
}

// 10-bit code of one luma sample (layout 1: P010, layout 0: planar yuv420p10le).
__device__ __forceinline__ unsigned int load_luma_code(
    const unsigned char* y_plane, int x, int y, int y_stride, int layout
) {
    const int offset = y * y_stride + x * 2;
    const unsigned short raw =
        (unsigned short)y_plane[offset] | ((unsigned short)y_plane[offset + 1] << 8);
    return layout == 1 ? (raw >> 6) & 1023u : raw & 1023u;
}

// 10-bit Cb and Cr codes of one chroma sample.
__device__ __forceinline__ void load_chroma_codes(
    const unsigned char* u_plane,
    const unsigned char* v_plane,
    int cx,
    int cy,
    int u_stride,
    int v_stride,
    int layout,
    unsigned int* cb_code,
    unsigned int* cr_code
) {
    if (layout == 1) {
        const int uv_offset = cy * u_stride + cx * 4;
        const unsigned short raw_u =
            (unsigned short)u_plane[uv_offset] |
            ((unsigned short)u_plane[uv_offset + 1] << 8);
        const unsigned short raw_v =
            (unsigned short)u_plane[uv_offset + 2] |
            ((unsigned short)u_plane[uv_offset + 3] << 8);
        *cb_code = (raw_u >> 6) & 1023u;
        *cr_code = (raw_v >> 6) & 1023u;
    } else {
        const int u_offset = cy * u_stride + cx * 2;
        const int v_offset = cy * v_stride + cx * 2;
        *cb_code = ((unsigned int)u_plane[u_offset] |
            ((unsigned int)u_plane[u_offset + 1] << 8)) & 1023u;
        *cr_code = ((unsigned int)v_plane[v_offset] |
            ((unsigned int)v_plane[v_offset + 1] << 8)) & 1023u;
    }
}

// The spec composer's luma down-sampling to chroma sample (cx, cy); mirrors
// hlg.rs downsample_luma. Taps outside the frame repeat its edge, so no padding is read.
__device__ __forceinline__ unsigned int downsample_luma(
    const unsigned char* y_plane, int width, int height, int y_stride, int layout, int cx, int cy
) {
    int x = 2 * cx;
    const int left = max(x - 1, 0);
    const int right = min(x + 1, width - 1);
    x = min(x, width - 1);
    unsigned int rows[2];
    for (int k = 0; k < 2; k++) {
        const int y = min(2 * cy + k, height - 1);
        rows[k] = (load_luma_code(y_plane, left, y, y_stride, layout) +
                   2u * load_luma_code(y_plane, x, y, y_stride, layout) +
                   load_luma_code(y_plane, right, y, y_stride, layout) + 2u) >> 2;
    }
    return (rows[0] + rows[1] + 1u) >> 1;
}

// Composed (reshaped) Cb and Cr of every chroma sample of a rectangle, interleaved, at
// composed[2 * ((cy - cy0) * rect_width + (cx - cx0)) + component]. Mirrors frame.rs
// ComposedChroma: the MMR on the down-sampled luma, Dovi84Decoder::composed_chroma. Every
// thread writes its own elements; nothing is combined across threads.
extern "C" __global__ void compose_chroma(
    const unsigned char* y_plane,
    const unsigned char* u_plane,
    const unsigned char* v_plane,
    const float* dovi_params,
    float* composed,
    int width,
    int height,
    int y_stride,
    int u_stride,
    int v_stride,
    int layout,
    int cx0,
    int cy0,
    int rect_width,
    int rect_height
) {
    const long long count = (long long)rect_width * rect_height;
    const long long grid_step = (long long)gridDim.x * blockDim.x;
    for (long long index = (long long)blockIdx.x * blockDim.x + threadIdx.x;
         index < count;
         index += grid_step) {
        const int cx = cx0 + (int)(index % rect_width);
        const int cy = cy0 + (int)(index / rect_width);
        const unsigned int mmr_luma =
            downsample_luma(y_plane, width, height, y_stride, layout, cx, cy);
        unsigned int cb_code;
        unsigned int cr_code;
        load_chroma_codes(u_plane, v_plane, cx, cy, u_stride, v_stride, layout, &cb_code, &cr_code);
        const float y = __fdiv_rn((float)mmr_luma, 1023.0f);
        const float u = __fdiv_rn((float)cb_code, 1023.0f);
        const float v = __fdiv_rn((float)cr_code, 1023.0f);
        const float* clamp = dovi_params + DOVI_CHROMA_CLAMP;
        composed[2 * index] = dovi84_reshape_chroma(dovi_params + DOVI_MMR_CB, clamp, y, u, v);
        composed[2 * index + 1] = dovi84_reshape_chroma(dovi_params + DOVI_MMR_CR, clamp, y, u, v);
    }
}

// The two chroma samples and weights that interpolate luma position pos; mirrors hlg.rs
// chroma_taps.
__device__ __forceinline__ void chroma_taps(
    int pos, int len, int centred, int* j0, float* w0, int* j1, float* w1
) {
    const int j = min(pos / 2, len - 1);
    const int last = len - 1;
    *j0 = j;
    if (!centred) {
        if ((pos & 1) == 0) {
            *w0 = 1.0f;
            *j1 = j;
            *w1 = 0.0f;
        } else {
            *w0 = 0.5f;
            *j1 = min(j + 1, last);
            *w1 = 0.5f;
        }
    } else {
        *w0 = 0.75f;
        *j1 = (pos & 1) == 0 ? max(j - 1, 0) : min(j + 1, last);
        *w1 = 0.25f;
    }
}

// Bilinear upsampling of one composed-chroma component to luma position (x, y); mirrors
// hlg.rs upsample_chroma operation for operation.
__device__ __forceinline__ float upsample_chroma(
    const float* composed,
    int component,
    int cx0,
    int cy0,
    int rect_width,
    int chroma_width,
    int chroma_height,
    int centred,
    int x,
    int y
) {
    int c0, c1, r0, r1;
    float cw0, cw1, rw0, rw1;
    chroma_taps(x, chroma_width, 0, &c0, &cw0, &c1, &cw1);
    chroma_taps(y, chroma_height, centred, &r0, &rw0, &r1, &rw1);
    const int a0 = 2 * ((r0 - cy0) * rect_width + (c0 - cx0)) + component;
    const int b0 = 2 * ((r0 - cy0) * rect_width + (c1 - cx0)) + component;
    const int a1 = 2 * ((r1 - cy0) * rect_width + (c0 - cx0)) + component;
    const int b1 = 2 * ((r1 - cy0) * rect_width + (c1 - cx0)) + component;
    const float row0 = __fadd_rn(__fmul_rn(cw0, composed[a0]), __fmul_rn(cw1, composed[b0]));
    const float row1 = __fadd_rn(__fmul_rn(cw0, composed[a1]), __fmul_rn(cw1, composed[b1]));
    return __fadd_rn(__fmul_rn(rw0, row0), __fmul_rn(rw1, row1));
}

// Where the composed chroma of a frame lives (HLG only).
struct Composed {
    const float* values;
    int cx0;
    int cy0;
    int rect_width;
    int chroma_width;
    int chroma_height;
    int centred;
};

// Everything the kernel derives from one luma pixel and its co-sited chroma sample.
struct Sample {
    unsigned int code;
    unsigned int cb_code;
    unsigned int cr_code;
    float luma_pq;
    float rgb_peak_pq;
    // PQ path: linear-light luminance / 10000 nits (`pixel_light`); 0 for HLG and when
    // load_sample gets no EOTF table.
    float light;
    int pq_bin;
};

// The PQ-path R'G'B' of one pixel: the same non-constant-luminance approximation as the CPU
// path (frame/reduced_set.rs `pq_rgb`), mixing the PQ-encoded signal directly in Y'CbCr space.
// The _rn intrinsics keep NVRTC from contracting multiply-adds into FMAs, so the result matches
// the CPU bit for bit.
__device__ __forceinline__ void pq_rgb(
    unsigned int code, unsigned int cb_code, unsigned int cr_code,
    float* red, float* green, float* blue
) {
    const float y_signal = __fdiv_rn((float)((int)code - 64), 876.0f);
    const float cb = __fdiv_rn(__fsub_rn((float)cb_code, 512.0f), 896.0f);
    const float cr = __fdiv_rn(__fsub_rn((float)cr_code, 512.0f), 896.0f);
    *red = __fadd_rn(y_signal, __fmul_rn(1.4746f, cr));
    *blue = __fadd_rn(y_signal, __fmul_rn(1.8814f, cb));
    *green = __fdiv_rn(
        __fsub_rn(__fsub_rn(y_signal, __fmul_rn(0.2627f, *red)), __fmul_rn(0.0593f, *blue)),
        0.6780f);
}

// ST 2084 EOTF, normalized PQ signal to linear light / 10000 nits, by linear interpolation in
// the table frame/reduced_set.rs uploads (PQ_EOTF_LUT, EOTF_LUT_INTERVALS + 1 entries); mirrors
// reduced_set.rs `eotf`.
#define EOTF_LUT_INTERVALS 4096

__device__ __forceinline__ float pq_eotf(const float* lut, float signal) {
    const float position = __fmul_rn(signal, (float)EOTF_LUT_INTERVALS);
    int index = (int)position;
    if (index > EOTF_LUT_INTERVALS - 1) {
        index = EOTF_LUT_INTERVALS - 1;
    }
    const float fraction = __fsub_rn(position, (float)index);
    return __fadd_rn(lut[index], __fmul_rn(fraction, __fsub_rn(lut[index + 1], lut[index])));
}

// Linear-light BT.2020 luminance / 10000 nits of one pixel's PQ R'G'B', each component clamped
// to [0, 1] before the EOTF; mirrors frame/light.rs `pixel_light` operation for operation.
__device__ __forceinline__ float pixel_light(
    const float* eotf_lut, float red, float green, float blue
) {
    const float r = pq_eotf(eotf_lut, fminf(fmaxf(red, 0.0f), 1.0f));
    const float g = pq_eotf(eotf_lut, fminf(fmaxf(green, 0.0f), 1.0f));
    const float b = pq_eotf(eotf_lut, fminf(fmaxf(blue, 0.0f), 1.0f));
    return __fadd_rn(__fadd_rn(__fmul_rn(0.2627f, r), __fmul_rn(0.6780f, g)),
        __fmul_rn(0.0593f, b));
}

// eotf_lut may be NULL (the grain statistics' neighbour sample): then no light is computed.
__device__ __forceinline__ Sample load_sample(
    const unsigned char* y_plane,
    const unsigned char* u_plane,
    const unsigned char* v_plane,
    const float* transfer_lut,
    const float* eotf_lut,
    const float* dovi_params,
    const Composed composed,
    int x,
    int y,
    int y_stride,
    int u_stride,
    int v_stride,
    int layout,
    int dovi84_rgb,
    int peak_is_max_rgb
) {
    Sample sample;
    sample.code = load_luma_code(y_plane, x, y, y_stride, layout);
    sample.luma_pq = transfer_lut[sample.code];

    // The 4:2:0 chroma sample of this pixel's 2x2 quad (the PQ path and the hue histogram).
    load_chroma_codes(u_plane, v_plane, x >> 1, y >> 1, u_stride, v_stride, layout,
        &sample.cb_code, &sample.cr_code);

    if (dovi84_rgb) {
        // HLG: the composed chroma upsampled to this pixel (compose_chroma ran first).
        const float cb = upsample_chroma(composed.values, 0, composed.cx0, composed.cy0,
            composed.rect_width, composed.chroma_width, composed.chroma_height,
            composed.centred, x, y);
        const float cr = upsample_chroma(composed.values, 1, composed.cx0, composed.cy0,
            composed.rect_width, composed.chroma_width, composed.chroma_height,
            composed.centred, x, y);
        sample.rgb_peak_pq = dovi84_max_rgb_composed(dovi_params, sample.code, cb, cr);
        sample.light = 0.0f;
    } else {
        // Same non-constant-luminance approximation as the CPU path (frame.rs).
        float red;
        float green;
        float blue;
        pq_rgb(sample.code, sample.cb_code, sample.cr_code, &red, &green, &blue);
        const float peak = fmaxf(red, fmaxf(green, blue));
        sample.rgb_peak_pq = fminf(fmaxf(peak, 0.0f), 1.0f);
        sample.light = eotf_lut ? pixel_light(eotf_lut, red, green, blue) : 0.0f;
    }

    const float peak_pq = peak_is_max_rgb ? sample.rgb_peak_pq : sample.luma_pq;
    int pq_bin = (int)__fadd_rn(__fmul_rn(peak_pq, (float)(PQ_BINS - 1)), 0.5f);
    if (pq_bin < 0) {
        pq_bin = 0;
    }
    if (pq_bin > PQ_BINS - 1) {
        pq_bin = PQ_BINS - 1;
    }
    sample.pq_bin = pq_bin;
    return sample;
}

extern "C" __global__ void analyze_frame(
    const unsigned char* y_plane,
    const unsigned char* u_plane,
    const unsigned char* v_plane,
    const float* transfer_lut,
    const float* eotf_lut,
    const unsigned short* luminance_bin_lut,
    const unsigned char* hue_lut,
    const float* dovi_params,
    const float* composed_values,
    unsigned int* results,
    float* max_rgb_dump,
    int width,
    int height,
    int y_stride,
    int u_stride,
    int v_stride,
    int crop_x,
    int crop_y,
    int crop_width,
    int crop_height,
    int sample_stride,
    int layout,
    int sample_count,
    int dovi84_rgb,
    int peak_is_max_rgb,
    int grain_stats,
    int cx0,
    int cy0,
    int rect_width,
    int chroma_width,
    int chroma_height,
    int centred
) {
    const Composed composed = {
        composed_values, cx0, cy0, rect_width, chroma_width, chroma_height, centred};
    __shared__ unsigned int s_lum[LUM_BINS];
    __shared__ unsigned int s_hue[HUE_BINS];
    __shared__ unsigned int s_pq[PQ_BINS];
    __shared__ unsigned int s_diff[DIFF_WORDS];
    __shared__ unsigned long long s_sum_luma;
    __shared__ unsigned long long s_sum_rgb;
    __shared__ unsigned long long s_sum_light;
    __shared__ unsigned int s_count;
    __shared__ unsigned int s_max_luma;
    __shared__ unsigned int s_max_rgb;

    for (int bin = threadIdx.x; bin < LUM_BINS; bin += blockDim.x) {
        s_lum[bin] = 0;
    }
    for (int bin = threadIdx.x; bin < HUE_BINS; bin += blockDim.x) {
        s_hue[bin] = 0;
    }
    for (int bin = threadIdx.x; bin < PQ_BINS; bin += blockDim.x) {
        s_pq[bin] = 0;
    }
    for (int bin = threadIdx.x; bin < DIFF_WORDS; bin += blockDim.x) {
        s_diff[bin] = 0;
    }
    if (threadIdx.x == 0) {
        s_sum_luma = 0ull;
        s_sum_rgb = 0ull;
        s_sum_light = 0ull;
        s_count = 0u;
        s_max_luma = 0u;
        s_max_rgb = 0u;
    }
    __syncthreads();

    // Per-thread partials, reduced per warp and then per block after the loop. A grid of
    // a few blocks per SM strides over the samples, so the shared-histogram clear and
    // flush run a few hundred times per frame instead of once per 256 samples.
    unsigned long long t_sum_luma = 0ull;
    unsigned long long t_sum_rgb = 0ull;
    unsigned long long t_sum_light = 0ull;
    unsigned int t_count = 0u;
    unsigned int t_max_luma = 0u;
    unsigned int t_max_rgb = 0u;

    const long long grid_step = (long long)gridDim.x * blockDim.x;
    for (long long index = (long long)blockIdx.x * blockDim.x + threadIdx.x;
         index < sample_count;
         index += grid_step) {
        const int sample_index = (int)index;
        const int sample_width = (crop_width + sample_stride - 1) / sample_stride;
        const int sx = sample_index % sample_width;
        const int sy = sample_index / sample_width;
        const int x = crop_x + sx * sample_stride;
        const int y = crop_y + sy * sample_stride;

        if (x < crop_x + crop_width && y < crop_y + crop_height && x < width && y < height) {
            const Sample sample = load_sample(
                y_plane, u_plane, v_plane, transfer_lut, eotf_lut, dovi_params, composed, x, y,
                y_stride, u_stride, v_stride, layout, dovi84_rgb, peak_is_max_rgb);
            const unsigned int code = sample.code;
            const unsigned int cb_code = sample.cb_code;
            const unsigned int cr_code = sample.cr_code;
            const float luma_pq = sample.luma_pq;
            const float rgb_peak_pq = sample.rgb_peak_pq;
            // HDR_ANALYZER_DUMP_MAX_RGB: every sample's max-RGB, at its own index.
            if (max_rgb_dump) {
                max_rgb_dump[sample_index] = rgb_peak_pq;
            }
            atomicAdd(&s_lum[luminance_bin_lut[code]], 1u);
            t_max_luma = max(t_max_luma, __float_as_uint(luma_pq));
            t_max_rgb = max(t_max_rgb, __float_as_uint(rgb_peak_pq));
            atomicAdd(&s_pq[sample.pq_bin], 1u);

            // Grain statistics, as frame.rs `record_cross_quad_diff`: on every luma row the
            // first pixel of each chroma quad inside the crop is compared with the one of
            // the quad to its left. With a sampling stride the same rule runs on the grid
            // of sampled pixels; the compared pixels are then 2 * stride apart and picture
            // detail inflates sigma, so the estimator is only meaningful at stride 1. The
            // neighbour is read by position, so the count does not depend on which thread
            // handles which sample.
            if (grain_stats) {
                const int column = sample_stride == 1 ? x : sx;
                const int first_column = sample_stride == 1 ? crop_x : 0;
                const int quad = column >> 1;
                const int quad_column = max(quad * 2, first_column);
                if (column == quad_column && quad > (first_column >> 1)) {
                    const int previous_column = max((quad - 1) * 2, first_column);
                    const int previous_x = sample_stride == 1
                        ? previous_column
                        : crop_x + previous_column * sample_stride;
                    const Sample previous = load_sample(
                        y_plane, u_plane, v_plane, transfer_lut, nullptr, dovi_params, composed,
                        previous_x, y,
                        y_stride, u_stride, v_stride, layout, dovi84_rgb, peak_is_max_rgb);
                    const int brighter = max(sample.pq_bin, previous.pq_bin);
                    const int band = min(brighter >> 8, DIFF_BANDS - 1);
                    const int difference = min(abs(sample.pq_bin - previous.pq_bin), DIFF_BINS - 1);
                    atomicAdd(&s_diff[band * DIFF_BINS + difference], 1u);
                }
            }

            t_sum_luma += fixed_point(luma_pq);
            t_sum_rgb += fixed_point(rgb_peak_pq);
            t_sum_light += fixed_point(sample.light);
            t_count += 1u;

            // One hue sample per chroma sample (only the even-even pixel of each quad).
            if ((x & 1) == 0 && (y & 1) == 0) {
                // The CPU's table of every 10-bit chroma pair (histogram.rs `hue_lut`, 0xFF = no
                // hue), so both backends bin every pixel alike (ROADMAP E12.3).
                const unsigned int hue_bin = hue_lut[(cb_code << 10) | cr_code];
                if (hue_bin != 0xFFu) {
                    atomicAdd(&s_hue[hue_bin], 1u);
                }
            }
        }
    }

    // blockDim.x is a multiple of 32 and every thread reaches this point, so all lanes of
    // each warp take part in the shuffles; lanes without samples contribute zeros.
    t_sum_luma = warp_sum_u64(t_sum_luma);
    t_sum_rgb = warp_sum_u64(t_sum_rgb);
    t_sum_light = warp_sum_u64(t_sum_light);
    t_count = warp_sum_u32(t_count);
    t_max_luma = warp_max_u32(t_max_luma);
    t_max_rgb = warp_max_u32(t_max_rgb);
    if ((threadIdx.x & 31) == 0 && t_count != 0) {
        atomicAdd(&s_sum_luma, t_sum_luma);
        atomicAdd(&s_sum_rgb, t_sum_rgb);
        atomicAdd(&s_sum_light, t_sum_light);
        atomicAdd(&s_count, t_count);
        atomicMax(&s_max_luma, t_max_luma);
        atomicMax(&s_max_rgb, t_max_rgb);
    }
    __syncthreads();

    unsigned long long* sums = (unsigned long long*)(results + SUMS_WORD);
    for (int bin = threadIdx.x; bin < LUM_BINS; bin += blockDim.x) {
        if (s_lum[bin] != 0) {
            atomicAdd(&results[bin], s_lum[bin]);
        }
    }
    for (int bin = threadIdx.x; bin < HUE_BINS; bin += blockDim.x) {
        if (s_hue[bin] != 0) {
            atomicAdd(&results[LUM_BINS + bin], s_hue[bin]);
        }
    }
    for (int bin = threadIdx.x; bin < PQ_BINS; bin += blockDim.x) {
        if (s_pq[bin] != 0) {
            atomicAdd(&results[PQ_HIST_BASE + bin], s_pq[bin]);
        }
    }
    if (grain_stats) {
        for (int bin = threadIdx.x; bin < DIFF_WORDS; bin += blockDim.x) {
            if (s_diff[bin] != 0) {
                atomicAdd(&results[DIFF_WORD + bin], s_diff[bin]);
            }
        }
    }
    if (threadIdx.x == 0) {
        if (s_count != 0) {
            atomicAdd(&sums[0], s_sum_luma);
            atomicAdd(&sums[1], s_sum_rgb);
            atomicAdd(&sums[2], (unsigned long long)s_count);
            atomicAdd(&sums[3], s_sum_light);
        }
        atomicMax(&results[MAX_LUMA_WORD], s_max_luma);
        atomicMax(&results[MAX_RGB_WORD], s_max_rgb);
    }
}

// --peak-estimator st2094-10: the SMPTE ST 2094-10 reduced pixel set (§6.1.2), PQ path, as
// frame/reduced_set.rs `reduced_set_extrema`, same f32 operations in the same order. Non-
// overlapping 2x2 blocks anchored at the crop's top-left (partial at an odd right or bottom
// edge); each pixel's R'G'B' from its own 4:2:0 chroma sample, clamped to [0, 1], to linear light
// through the EOTF table, averaged per block. extrema (2 u32 words, cleared before each launch):
//   [0] highest block max-RGB, linear light (f32 bit pattern)
//   [1] 0xffffffff minus the f32 bit pattern of the lowest block min-RGB, so atomicMax on a
//       cleared word gives the minimum; 0 means no block
// All values are non-negative, so their bit patterns order like the floats and the maxima
// are order-independent.
extern "C" __global__ void reduced_set_extrema(
    const unsigned char* y_plane,
    const unsigned char* u_plane,
    const unsigned char* v_plane,
    const float* eotf_lut,
    unsigned int* extrema,
    int width,
    int height,
    int y_stride,
    int u_stride,
    int v_stride,
    int crop_x,
    int crop_y,
    int crop_width,
    int crop_height,
    int layout
) {
    __shared__ unsigned int s_high;
    __shared__ unsigned int s_low;
    if (threadIdx.x == 0) {
        s_high = 0u;
        s_low = 0u;
    }
    __syncthreads();

    const int x_end = min(crop_x + crop_width, width);
    const int y_end = min(crop_y + crop_height, height);
    const int block_columns = (x_end - crop_x + 1) / 2;
    const int block_rows = (y_end - crop_y + 1) / 2;
    const long long block_count =
        block_columns > 0 && block_rows > 0 ? (long long)block_columns * block_rows : 0;
    unsigned int t_high = 0u;
    unsigned int t_low = 0u;
    const long long grid_step = (long long)gridDim.x * blockDim.x;
    for (long long index = (long long)blockIdx.x * blockDim.x + threadIdx.x;
         index < block_count;
         index += grid_step) {
        const int x0 = crop_x + 2 * (int)(index % block_columns);
        const int y0 = crop_y + 2 * (int)(index / block_columns);
        float sums[3] = {0.0f, 0.0f, 0.0f};
        int count = 0;
        for (int y = y0; y < min(y0 + 2, y_end); y++) {
            for (int x = x0; x < min(x0 + 2, x_end); x++) {
                const unsigned int code = load_luma_code(y_plane, x, y, y_stride, layout);
                unsigned int cb_code;
                unsigned int cr_code;
                load_chroma_codes(u_plane, v_plane, x >> 1, y >> 1, u_stride, v_stride, layout,
                    &cb_code, &cr_code);
                float rgb[3];
                pq_rgb(code, cb_code, cr_code, &rgb[0], &rgb[1], &rgb[2]);
                for (int k = 0; k < 3; k++) {
                    const float component = fminf(fmaxf(rgb[k], 0.0f), 1.0f);
                    sums[k] = __fadd_rn(sums[k], pq_eotf(eotf_lut, component));
                }
                count += 1;
            }
        }
        if (count != 0) {
            const float red = __fdiv_rn(sums[0], (float)count);
            const float green = __fdiv_rn(sums[1], (float)count);
            const float blue = __fdiv_rn(sums[2], (float)count);
            const float high = fmaxf(red, fmaxf(green, blue));
            const float low = fminf(red, fminf(green, blue));
            t_high = max(t_high, __float_as_uint(high));
            t_low = max(t_low, 0xffffffffu - __float_as_uint(low));
        }
    }

    t_high = warp_max_u32(t_high);
    t_low = warp_max_u32(t_low);
    if ((threadIdx.x & 31) == 0) {
        atomicMax(&s_high, t_high);
        atomicMax(&s_low, t_low);
    }
    __syncthreads();
    if (threadIdx.x == 0) {
        atomicMax(&extrema[0], s_high);
        atomicMax(&extrema[1], s_low);
    }
}
