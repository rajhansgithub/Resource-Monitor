#include "CDarwin.h"

#include <arpa/inet.h>
#include <dlfcn.h>
#include <errno.h>
#include <ifaddrs.h>
#include <math.h>
#include <net/if.h>
#include <net/if_dl.h>
#include <net/route.h>
#include <netinet/in.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/sysctl.h>
#include <sys/types.h>

#include <mach/mach.h>
#include <mach/vm_page_size.h>

#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOKitLib.h>

// ------------------------------------------------------------------ misc

uint64_t rm_kernel_page_size(void) {
    return (uint64_t)vm_kernel_page_size;
}

// processor_set_default / processor_set_statistics are old Mach calls that newer SDKs hide behind
// availability markers. Resolve them at run time: if they are gone the thread count stays unknown.
typedef int (*rm_pset_default_fn)(uint32_t host, uint32_t *pset);
typedef int (*rm_pset_stats_fn)(uint32_t pset, int flavor, int *info, uint32_t *count);

int32_t rm_thread_count(void) {
    static int resolved = 0;
    static rm_pset_default_fn pset_default = NULL;
    static rm_pset_stats_fn pset_stats = NULL;
    if (!resolved) {
        resolved = 1;
        pset_default = (rm_pset_default_fn)dlsym(RTLD_DEFAULT, "processor_set_default");
        pset_stats = (rm_pset_stats_fn)dlsym(RTLD_DEFAULT, "processor_set_statistics");
    }
    if (!pset_default || !pset_stats) return -1;

    // mach_host_self() adds a port reference on every call: ask once, keep the name.
    static mach_port_t host = 0;
    if (host == 0) host = mach_host_self();
    uint32_t pset = 0;
    if (pset_default((uint32_t)host, &pset) != 0 || pset == 0) return -1;
    // struct processor_set_load_info { int task_count; int thread_count; int load_average; int mach_factor; }
    int info[4] = {0, 0, 0, 0};
    uint32_t count = 4;
    int kr = pset_stats(pset, 4 /* PROCESSOR_SET_LOAD_INFO */, info, &count);
    mach_port_deallocate(mach_task_self(), (mach_port_t)pset);
    if (kr != 0 || count < 2) return -1;
    return info[1] > 0 ? (int32_t)info[1] : -1;
}

int32_t rm_cpu_speed_limit(void) {
    typedef int (*fn_t)(CFDictionaryRef *);
    static int resolved = 0;
    static fn_t fn = NULL;
    if (!resolved) {
        resolved = 1;
        fn = (fn_t)dlsym(RTLD_DEFAULT, "IOPMCopyCPUPowerStatus");
    }
    if (!fn) return -1;
    CFDictionaryRef dict = NULL;
    if (fn(&dict) != 0 || dict == NULL) return -1;
    int32_t out = -1;
    CFTypeRef v = CFDictionaryGetValue(dict, CFSTR("CPU_Speed_Limit"));
    if (v != NULL && CFGetTypeID(v) == CFNumberGetTypeID()) {
        int n = 0;
        if (CFNumberGetValue((CFNumberRef)v, kCFNumberIntType, &n)) out = (int32_t)n;
    }
    CFRelease(dict);
    return out;
}

int32_t rm_ancestor_class_contains(uint32_t entry, const char *needle) {
    if (entry == 0 || needle == NULL) return 0;
    io_registry_entry_t cur = (io_registry_entry_t)entry;
    IOObjectRetain(cur);  // so every step can release what it holds, including the first
    for (int depth = 0; depth < 12; depth++) {
        io_name_t cls;
        cls[0] = 0;
        if (IOObjectGetClass(cur, cls) == KERN_SUCCESS && strstr(cls, needle) != NULL) {
            IOObjectRelease(cur);
            return 1;
        }
        io_registry_entry_t parent = 0;
        kern_return_t kr = IORegistryEntryGetParentEntry(cur, kIOServicePlane, &parent);
        IOObjectRelease(cur);
        if (kr != KERN_SUCCESS || parent == 0) return 0;
        cur = parent;
    }
    IOObjectRelease(cur);
    return 0;
}

// ------------------------------------------------------------------ network

static uint8_t *g_ifbuf = NULL;
static size_t g_ifbuf_cap = 0;

int32_t rm_netif_list(rm_netif_t *out, int32_t cap) {
    int mib[6] = {CTL_NET, PF_ROUTE, 0, 0, NET_RT_IFLIST2, 0};
    size_t len = 0;
    // The size query walks the whole interface list too, so it is only made when the buffer from the
    // previous call is missing or too small (the buffer keeps 25 % + 4 KB of slack).
    int need_size = (g_ifbuf == NULL);
    for (int attempt = 0; attempt < 4; attempt++) {
        if (need_size) {
            len = 0;
            if (sysctl(mib, 6, NULL, &len, NULL, 0) < 0) return -1;
            size_t need = len + len / 4 + 4096;
            if (need > g_ifbuf_cap) {
                uint8_t *nb = (uint8_t *)realloc(g_ifbuf, need);
                if (nb == NULL) return -1;
                g_ifbuf = nb;
                g_ifbuf_cap = need;
            }
        }
        len = g_ifbuf_cap;
        if (sysctl(mib, 6, g_ifbuf, &len, NULL, 0) == 0) break;
        if (errno != ENOMEM || attempt == 3) return -1;
        need_size = 1;
    }

    int32_t found = 0;
    uint8_t *next = g_ifbuf;
    uint8_t *end = g_ifbuf + len;
    while (next + sizeof(struct if_msghdr) <= end) {
        struct if_msghdr *ifm = (struct if_msghdr *)next;
        if (ifm->ifm_msglen == 0) break;
        if (ifm->ifm_type == RTM_IFINFO2) {
            struct if_msghdr2 *if2m = (struct if_msghdr2 *)ifm;
            if (found < cap && out != NULL) {
                rm_netif_t *o = &out[found];
                memset(o, 0, sizeof(*o));
                // The interface name rides in the sockaddr_dl right behind the header.
                if ((if2m->ifm_addrs & RTA_IFP) != 0) {
                    struct sockaddr_dl *sdl = (struct sockaddr_dl *)(if2m + 1);
                    size_t n = sdl->sdl_nlen;
                    if (n > sizeof(o->name) - 1) n = sizeof(o->name) - 1;
                    memcpy(o->name, sdl->sdl_data, n);
                    o->name[n] = 0;
                }
                o->index = (uint32_t)if2m->ifm_index;
                o->flags = (uint32_t)if2m->ifm_flags;
                o->type = (uint32_t)if2m->ifm_data.ifi_type;
                o->baudrate = (uint64_t)if2m->ifm_data.ifi_baudrate;
                o->ibytes = (uint64_t)if2m->ifm_data.ifi_ibytes;
                o->obytes = (uint64_t)if2m->ifm_data.ifi_obytes;
            }
            found++;
        }
        next += ifm->ifm_msglen;
    }
    return found;
}

int32_t rm_ipv4_list(rm_ipv4_t *out, int32_t cap) {
    struct ifaddrs *list = NULL;
    if (getifaddrs(&list) != 0) return -1;
    int32_t n = 0;
    for (struct ifaddrs *p = list; p != NULL && n < cap; p = p->ifa_next) {
        if (p->ifa_addr == NULL || p->ifa_addr->sa_family != AF_INET) continue;
        if ((p->ifa_flags & IFF_UP) == 0) continue;
        int dup = 0;
        for (int32_t i = 0; i < n; i++) {
            if (strncmp(out[i].name, p->ifa_name, sizeof(out[i].name)) == 0) { dup = 1; break; }
        }
        if (dup) continue;
        const struct sockaddr_in *sin = (const struct sockaddr_in *)p->ifa_addr;
        memset(&out[n], 0, sizeof(out[n]));
        strlcpy(out[n].name, p->ifa_name, sizeof(out[n].name));
        if (inet_ntop(AF_INET, &sin->sin_addr, out[n].addr, sizeof(out[n].addr)) == NULL) continue;
        n++;
    }
    freeifaddrs(list);
    return n;
}

// ------------------------------------------------------------------ SMC

// Wire format of the AppleSMC user client (selector 2, "kSMCHandleYPCEvent"). 80 bytes.
typedef struct {
    char major, minor, build, reserved;
    uint16_t release;
} rm_smc_vers_t;

typedef struct {
    uint16_t version;
    uint16_t length;
    uint32_t cpuPLimit;
    uint32_t gpuPLimit;
    uint32_t memPLimit;
} rm_smc_plimit_t;

typedef struct {
    uint32_t dataSize;
    uint32_t dataType;
    uint8_t dataAttributes;
} rm_smc_keyinfo_t;

typedef struct {
    uint32_t key;
    rm_smc_vers_t vers;
    rm_smc_plimit_t pLimitData;
    rm_smc_keyinfo_t keyInfo;
    uint8_t result;
    uint8_t status;
    uint8_t data8;
    uint32_t data32;
    uint8_t bytes[32];
} rm_smc_data_t;

_Static_assert(sizeof(rm_smc_data_t) == 80, "AppleSMC key data must be 80 bytes");

#define RM_SMC_READ_BYTES 5
#define RM_SMC_READ_KEYINFO 9
#define RM_SMC_KEYINFO_CACHE 96

static io_connect_t g_smc = 0;
static struct { uint32_t key, type, size; } g_smc_cache[RM_SMC_KEYINFO_CACHE];
static int g_smc_cache_n = 0;

int32_t rm_smc_open(void) {
    if (g_smc != 0) return 0;
    io_service_t dev = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSMC"));
    if (dev == 0) return -1;
    io_connect_t conn = 0;
    kern_return_t kr = IOServiceOpen(dev, mach_task_self(), 0, &conn);
    IOObjectRelease(dev);
    if (kr != KERN_SUCCESS || conn == 0) return -1;
    g_smc = conn;
    g_smc_cache_n = 0;
    return 0;
}

void rm_smc_close(void) {
    if (g_smc != 0) IOServiceClose(g_smc);
    g_smc = 0;
    g_smc_cache_n = 0;
}

static int smc_call(const rm_smc_data_t *in, rm_smc_data_t *out) {
    size_t out_size = sizeof(*out);
    kern_return_t kr = IOConnectCallStructMethod(g_smc, 2, in, sizeof(*in), out, &out_size);
    return kr == KERN_SUCCESS ? 0 : -1;
}

int32_t rm_smc_read(uint32_t key, uint32_t *type, uint32_t *size, uint8_t *bytes) {
    if (g_smc == 0) return -1;
    rm_smc_data_t in, out;
    uint32_t ktype = 0, ksize = 0;

    int cached = 0;
    for (int i = 0; i < g_smc_cache_n; i++) {
        if (g_smc_cache[i].key == key) { ktype = g_smc_cache[i].type; ksize = g_smc_cache[i].size; cached = 1; break; }
    }
    if (!cached) {
        memset(&in, 0, sizeof(in));
        memset(&out, 0, sizeof(out));
        in.key = key;
        in.data8 = RM_SMC_READ_KEYINFO;
        if (smc_call(&in, &out) != 0) return -2;
        if (out.result != 0) return -3;  // 0x84: no such key
        ktype = out.keyInfo.dataType;
        ksize = out.keyInfo.dataSize;
        if (ksize == 0 || ksize > 32) return -4;
        if (g_smc_cache_n < RM_SMC_KEYINFO_CACHE) {
            g_smc_cache[g_smc_cache_n].key = key;
            g_smc_cache[g_smc_cache_n].type = ktype;
            g_smc_cache[g_smc_cache_n].size = ksize;
            g_smc_cache_n++;
        }
    }

    memset(&in, 0, sizeof(in));
    memset(&out, 0, sizeof(out));
    in.key = key;
    in.keyInfo.dataSize = ksize;
    in.data8 = RM_SMC_READ_BYTES;
    if (smc_call(&in, &out) != 0) return -5;
    if (out.result != 0) return -6;

    if (type) *type = ktype;
    if (size) *size = ksize;
    if (bytes) memcpy(bytes, out.bytes, ksize > 32 ? 32 : ksize);
    return 0;
}

// ------------------------------------------------------------------ HID temperature sensors

#define RM_HID_MAX 128

typedef void *(*rm_hid_create_fn)(CFAllocatorRef);
typedef int (*rm_hid_set_matching_fn)(void *, CFDictionaryRef);
typedef CFArrayRef (*rm_hid_copy_services_fn)(void *);
typedef void *(*rm_hid_copy_event_fn)(void *, int64_t, int32_t, int64_t);
typedef CFTypeRef (*rm_hid_copy_property_fn)(void *, CFStringRef);
typedef double (*rm_hid_float_fn)(void *, int32_t);

static int g_hid_resolved = 0;
static int g_hid_ok = 0;
static rm_hid_create_fn f_hid_create;
static rm_hid_set_matching_fn f_hid_set_matching;
static rm_hid_copy_services_fn f_hid_copy_services;
static rm_hid_copy_event_fn f_hid_copy_event;
static rm_hid_copy_property_fn f_hid_copy_property;
static rm_hid_float_fn f_hid_float;

static void *g_hid_client = NULL;
static CFArrayRef g_hid_services = NULL;
static int32_t g_hid_count = 0;
static char g_hid_names[RM_HID_MAX][64];

static int hid_resolve(void) {
    if (g_hid_resolved) return g_hid_ok;
    g_hid_resolved = 1;
    f_hid_create = (rm_hid_create_fn)dlsym(RTLD_DEFAULT, "IOHIDEventSystemClientCreate");
    f_hid_set_matching = (rm_hid_set_matching_fn)dlsym(RTLD_DEFAULT, "IOHIDEventSystemClientSetMatching");
    f_hid_copy_services = (rm_hid_copy_services_fn)dlsym(RTLD_DEFAULT, "IOHIDEventSystemClientCopyServices");
    f_hid_copy_event = (rm_hid_copy_event_fn)dlsym(RTLD_DEFAULT, "IOHIDServiceClientCopyEvent");
    f_hid_copy_property = (rm_hid_copy_property_fn)dlsym(RTLD_DEFAULT, "IOHIDServiceClientCopyProperty");
    f_hid_float = (rm_hid_float_fn)dlsym(RTLD_DEFAULT, "IOHIDEventGetFloatValue");
    g_hid_ok = f_hid_create && f_hid_set_matching && f_hid_copy_services && f_hid_copy_event &&
               f_hid_copy_property && f_hid_float;
    return g_hid_ok;
}

int32_t rm_hid_rescan(void) {
    if (!hid_resolve()) return -1;
    if (g_hid_client == NULL) {
        g_hid_client = f_hid_create(kCFAllocatorDefault);
        if (g_hid_client == NULL) return -1;
        int page = 0xff00, usage = 5;  // Apple vendor page, temperature sensor usage
        CFNumberRef n_page = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &page);
        CFNumberRef n_usage = CFNumberCreate(kCFAllocatorDefault, kCFNumberIntType, &usage);
        const void *keys[2] = {CFSTR("PrimaryUsagePage"), CFSTR("PrimaryUsage")};
        const void *vals[2] = {n_page, n_usage};
        CFDictionaryRef match = CFDictionaryCreate(kCFAllocatorDefault, keys, vals, 2,
                                                   &kCFTypeDictionaryKeyCallBacks,
                                                   &kCFTypeDictionaryValueCallBacks);
        if (match != NULL) {
            f_hid_set_matching(g_hid_client, match);
            CFRelease(match);
        }
        if (n_page) CFRelease(n_page);
        if (n_usage) CFRelease(n_usage);
    }
    if (g_hid_services != NULL) {
        CFRelease(g_hid_services);
        g_hid_services = NULL;
    }
    g_hid_count = 0;
    g_hid_services = f_hid_copy_services(g_hid_client);
    if (g_hid_services == NULL) return 0;
    CFIndex n = CFArrayGetCount(g_hid_services);
    if (n > RM_HID_MAX) n = RM_HID_MAX;
    for (CFIndex i = 0; i < n; i++) {
        g_hid_names[i][0] = 0;
        void *sc = (void *)CFArrayGetValueAtIndex(g_hid_services, i);
        CFTypeRef prop = sc ? f_hid_copy_property(sc, CFSTR("Product")) : NULL;
        if (prop != NULL) {
            if (CFGetTypeID(prop) == CFStringGetTypeID()) {
                CFStringGetCString((CFStringRef)prop, g_hid_names[i], sizeof(g_hid_names[i]), kCFStringEncodingUTF8);
            }
            CFRelease(prop);
        }
    }
    g_hid_count = (int32_t)n;
    return g_hid_count;
}

const char *rm_hid_name(int32_t i) {
    if (i < 0 || i >= g_hid_count) return "";
    return g_hid_names[i];
}

int32_t rm_hid_values(double *out, int32_t cap) {
    if (!g_hid_ok || g_hid_services == NULL) return -1;
    for (int32_t i = 0; i < g_hid_count && i < cap; i++) {
        out[i] = NAN;
        void *sc = (void *)CFArrayGetValueAtIndex(g_hid_services, i);
        if (sc == NULL) continue;
        // kIOHIDEventTypeTemperature = 15; the value field is (type << 16).
        void *ev = f_hid_copy_event(sc, 15, 0, 0);
        if (ev != NULL) {
            out[i] = f_hid_float(ev, 15 << 16);
            CFRelease((CFTypeRef)ev);
        }
    }
    return g_hid_count < cap ? g_hid_count : cap;
}
