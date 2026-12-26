#include <stdint.h>
#include <stdbool.h>
typedef void *RR;
RR _Nonnull rr_new(const char * _Nonnull root);
void rr_free(RR _Nonnull);
uint32_t rr_phase(RR _Nonnull);
const char * _Nullable rr_begin(RR _Nonnull,const char * _Nonnull);
bool rr_started(RR _Nonnull);
uint64_t rr_elapsed(RR _Nonnull);
bool rr_stop(RR _Nonnull);
void rr_abort(RR _Nonnull);
const char * _Nullable rr_finish(RR _Nonnull);
uint64_t rr_size(uint32_t,uint32_t,uint32_t);
uint32_t rr_bitrate(uint64_t,uint64_t,uint32_t,uint32_t);
bool rr_check(const char * _Nonnull path);
