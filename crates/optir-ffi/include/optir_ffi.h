#ifndef OPTIR_FFI_H
#define OPTIR_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Owned UTF-8 JSON buffer returned by optir_solve_buffer.
 * Release with optir_free_buffer once copied by the caller.
 */
typedef struct OptirBuffer {
    uint8_t *ptr;
    size_t len;
    size_t cap;
    int32_t status; /* 0 = OK, non-zero = error payload in UTF-8 buffer */
} OptirBuffer;

/**
 * Solve an OptimizationSnapshot+SolveConfig IpcRequest encoded as UTF-8 bytes in RAM.
 * No disk files or subprocesses are created.
 */
OptirBuffer optir_solve_buffer(const uint8_t *req_ptr, size_t req_len);

/**
 * Free a buffer previously returned by optir_solve_buffer. Safe on zeroed/null buffers.
 */
void optir_free_buffer(OptirBuffer buf);

#ifdef __cplusplus
}
#endif

#endif /* OPTIR_FFI_H */
