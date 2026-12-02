// Thin C wrappers around mtmd helper functions whose signatures pass or
// return structs by value (mtmd_helper_init_opt, mtmd_helper_bitmap_wrapper).
// Keeping that by-value ABI on the C side means the Rust bindings only see
// plain pointers, so upstream growing those structs can't corrupt the stack.
#include <stddef.h>
#include "mtmd.h"
#include "mtmd-helper.h"

static mtmd_bitmap * mullama_unwrap(struct mtmd_helper_bitmap_wrapper w) {
    if (w.video_ctx != NULL) {
        // Video input isn't supported through this path.
        mtmd_helper_video_free(w.video_ctx);
        if (w.bitmap != NULL) {
            mtmd_bitmap_free(w.bitmap);
        }
        return NULL;
    }
    return w.bitmap;
}

mtmd_bitmap * mullama_mtmd_bitmap_from_file(const mtmd_context * ctx, const char * fname) {
    return mullama_unwrap(
        mtmd_helper_bitmap_init_from_file(ctx, fname, false, mtmd_helper_init_opt_default()));
}

mtmd_bitmap * mullama_mtmd_bitmap_from_buf(const mtmd_context * ctx, const unsigned char * buf, size_t len) {
    return mullama_unwrap(
        mtmd_helper_bitmap_init_from_buf(ctx, buf, len, false, mtmd_helper_init_opt_default()));
}
