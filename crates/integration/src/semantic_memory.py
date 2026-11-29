"""Windows admission control for the pinned local CPU encoder.

No process termination, model unloading, or persistent OS changes.
This is admission control, not a memory reservation or global scheduler.
"""
import ctypes
import sys

NIGHTJAR_MIN_FREE_BYTES = 1536 * 1024 * 1024

def windows_available_memory():
    if sys.platform != "win32":
        return None

    class MemoryStatus(ctypes.Structure):
        _fields_ = [
            ("length", ctypes.c_uint32),
            ("load", ctypes.c_uint32),
            ("total_phys", ctypes.c_uint64),
            ("avail_phys", ctypes.c_uint64),
            ("total_page_file", ctypes.c_uint64),
            ("avail_page_file", ctypes.c_uint64),
            ("total_virtual", ctypes.c_uint64),
            ("avail_virtual", ctypes.c_uint64),
            ("avail_extended_virtual", ctypes.c_uint64),
        ]

    status = MemoryStatus()
    status.length = ctypes.sizeof(status)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    query = kernel.GlobalMemoryStatusEx
    query.argtypes = [ctypes.POINTER(MemoryStatus)]
    query.restype = ctypes.c_int
    if not query(ctypes.byref(status)):
        raise ctypes.WinError(ctypes.get_last_error())
    return min(status.avail_phys, status.avail_page_file)

def require_nightjar_headroom(probe=windows_available_memory):
    available = probe()
    if available is None:
        return  # No platform-specific admission claim outside Windows.
    if available < NIGHTJAR_MIN_FREE_BYTES:
        raise RuntimeError(
            "COMPOSER_MEMORY_PRESSURE: "
            f"{available // (1024 * 1024)} MiB available; "
            f"require {NIGHTJAR_MIN_FREE_BYTES // (1024 * 1024)} MiB "
            "before local NightJar inference. Retry when other workloads finish."
        )
