// Things Swift cannot (or should not) get from the SDK headers:
//   * the AppleSMC user-client wire struct (fans, Intel temperatures),
//   * the private IOHIDEventSystemClient entry points (Apple silicon temperatures), resolved with
//     dlsym at run time so a missing symbol never stops the app,
//   * if_msghdr2 / if_data64 (64-bit interface counters; getifaddrs' counters are 32-bit and wrap),
//   * a few tiny helpers that are simpler and cheaper in C.
//
// Every function here is plain C with primitive arguments. None of them is thread safe: the
// sampler calls them from one serial queue.
#ifndef CDARWIN_H
#define CDARWIN_H

#include <stdint.h>
#include <stddef.h>

// Device pages (NVMe health, interface media): see CDevices.h.
#include "CDevices.h"

#ifdef __cplusplus
extern "C" {
#endif

// ------------------------------------------------------------------ misc

/// Kernel page size in bytes (the unit of host_statistics64 counters).
uint64_t rm_kernel_page_size(void);

/// System-wide thread count from the default processor set, or -1 when the kernel will not say.
int32_t rm_thread_count(void);

/// IOPMCopyCPUPowerStatus -> CPU_Speed_Limit (0...100). -1 when unknown (always on Apple silicon).
int32_t rm_cpu_speed_limit(void);

/// 1 when `entry` or any ancestor in the IOService plane has a class name containing `needle`.
/// `entry` is an io_registry_entry_t (a mach port name); it is not consumed.
int32_t rm_ancestor_class_contains(uint32_t entry, const char *needle);

// ------------------------------------------------------------------ network

/// One network interface from sysctl NET_RT_IFLIST2 (64-bit counters).
typedef struct {
    char name[16];
    uint32_t index;
    uint32_t flags;      // IFF_* (0x1 UP, 0x40 RUNNING)
    uint32_t type;       // IFT_* (6 ethernet, 24 loopback, ...)
    uint64_t baudrate;   // bits per second, 0 when unknown
    uint64_t ibytes;
    uint64_t obytes;
} rm_netif_t;

/// Fills `out` (capacity `cap`) and returns the number of interfaces found (may equal `cap`
/// when truncated), or -1 on error.
int32_t rm_netif_list(rm_netif_t *out, int32_t cap);

/// One IPv4 address of an up interface, dotted quad.
typedef struct {
    char name[16];
    char addr[16];
} rm_ipv4_t;

/// First IPv4 address of every up interface. Returns the count or -1 on error.
int32_t rm_ipv4_list(rm_ipv4_t *out, int32_t cap);

// ------------------------------------------------------------------ SMC

/// Opens the AppleSMC user client. 0 on success, -1 when there is none (VMs, sandbox).
int32_t rm_smc_open(void);
void rm_smc_close(void);

/// Reads one key. `key` is the four characters packed big-endian ('T','C','0','P' -> 0x54433050).
/// On success (0) `*type` is the data type as a packed four-character code ('flt ', 'sp78',
/// 'fpe2', 'ui8 ' ...), `*size` the byte count and `bytes` (at least 32 bytes) the raw value.
/// Non-zero when the key does not exist or the call failed.
int32_t rm_smc_read(uint32_t key, uint32_t *type, uint32_t *size, uint8_t *bytes);

// ------------------------------------------------------------------ HID temperature sensors

/// (Re)builds the list of Apple silicon temperature services (usage page 0xff00, usage 5).
/// Returns the number of services, or -1 when the private API is not available.
int32_t rm_hid_rescan(void);

/// Product name of service `i` from the last rescan ("PMU tdie1", "gas gauge battery"), or "".
const char *rm_hid_name(int32_t i);

/// Current temperature (deg C) of every service of the last rescan, index-aligned with
/// rm_hid_name. NaN where a service gave no reading. Returns the number of services or -1.
int32_t rm_hid_values(double *out, int32_t cap);

#ifdef __cplusplus
}
#endif

#endif
