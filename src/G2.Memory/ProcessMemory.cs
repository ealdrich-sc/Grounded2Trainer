using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace G2.Memory;

/// <summary>Handle to the running game process.</summary>
public sealed class ProcessMemory : IMemory, IDisposable
{
    /// <summary>Process names to look for, in order: Xbox/GDK build first, then Steam builds.</summary>
    public static readonly string[] DefaultProcessNames =
    {
        "Grounded2-WinGDK-Shipping",
        "Grounded2Steam-Win64-Shipping",
        "Grounded2-Win64-Shipping",
    };

    private readonly Process _process;
    private nint _handle;

    public int ProcessId => _process.Id;
    public string ProcessName => _process.ProcessName;
    public ulong BaseAddress { get; }
    public int ModuleSize { get; }
    public bool CanWrite { get; }

    public bool HasExited
    {
        get => _handle == 0 || Native.WaitForSingleObject(_handle, 0) == 0; // signalled only when the process has really ended
    }

    private ProcessMemory(Process process, nint handle, bool canWrite, ulong baseAddress, int moduleSize)
    {
        _process = process;
        _handle = handle;
        CanWrite = canWrite;
        BaseAddress = baseAddress;
        ModuleSize = moduleSize;
    }

    /// <summary>Attaches to the first running process matching one of the names, or returns null if none is running.</summary>
    /// <exception cref="Win32Exception">The process exists but could not be opened (try running elevated).</exception>
    public static ProcessMemory? Attach(bool readOnly = false, params string[] processNames)
    {
        if (processNames.Length == 0) processNames = DefaultProcessNames;
        foreach (var name in processNames)
        {
            var proc = Process.GetProcessesByName(name).FirstOrDefault();
            if (proc == null) continue;

            uint access = Native.PROCESS_VM_READ | Native.PROCESS_QUERY_INFORMATION | Native.SYNCHRONIZE;
            if (!readOnly) access |= Native.PROCESS_VM_WRITE | Native.PROCESS_VM_OPERATION;
            nint handle = Native.OpenProcess(access, false, proc.Id);
            if (handle == 0) throw new Win32Exception(Marshal.GetLastWin32Error(), $"Could not open {name} (pid {proc.Id}).");

            try
            {
                var main = proc.MainModule ?? throw new InvalidOperationException("Process has no main module.");
                return new ProcessMemory(proc, handle, !readOnly, (ulong)main.BaseAddress, main.ModuleMemorySize);
            }
            catch
            {
                Native.CloseHandle(handle);
                throw;
            }
        }
        return null;
    }

    public ModuleImage CaptureImage() => ModuleImage.Capture(this, BaseAddress, ModuleSize);

    public unsafe bool TryRead(ulong address, Span<byte> buffer)
    {
        if (buffer.Length == 0) return true;
        fixed (byte* p = buffer)
            return Native.ReadProcessMemory(_handle, address, p, (nuint)buffer.Length, out var read) && read == (nuint)buffer.Length;
    }

    public unsafe bool TryWrite(ulong address, ReadOnlySpan<byte> data)
    {
        if (!CanWrite) return false;
        if (data.Length == 0) return true;
        fixed (byte* p = data)
            return Native.WriteProcessMemory(_handle, address, p, (nuint)data.Length, out var written) && written == (nuint)data.Length;
    }

    public bool TryWriteProtected(ulong address, ReadOnlySpan<byte> data)
    {
        if (!CanWrite) return false;
        if (!Native.VirtualProtectEx(_handle, address, (nuint)data.Length, Native.PAGE_EXECUTE_READWRITE, out uint old)) return false;
        bool ok = TryWrite(address, data);
        Native.VirtualProtectEx(_handle, address, (nuint)data.Length, old, out _);
        Native.FlushInstructionCache(_handle, address, (nuint)data.Length);
        return ok;
    }

    /// <summary>
    /// Allocates executable memory within rel32 range (±2 GB) of <paramref name="near"/>, for code caves.
    /// Returns 0 on failure.
    /// </summary>
    public ulong AllocateNear(ulong near, int size)
    {
        if (!CanWrite) return 0;
        const ulong Granularity = 0x10000, Reach = 0x7FF0_0000;
        ulong lo = near > Reach ? near - Reach : Granularity;
        ulong hi = near + Reach;
        ulong addr = lo;
        while (addr < hi && Native.VirtualQueryEx(_handle, addr, out var mbi, (nuint)Marshal.SizeOf<Native.MEMORY_BASIC_INFORMATION>()) != 0)
        {
            ulong regionEnd = mbi.BaseAddress + mbi.RegionSize;
            if (mbi.State == Native.MEM_FREE)
            {
                ulong candidate = (Math.Max(mbi.BaseAddress, lo) + Granularity - 1) & ~(Granularity - 1);
                if (candidate + (ulong)size <= regionEnd && candidate < hi)
                {
                    ulong got = Native.VirtualAllocEx(_handle, candidate, (nuint)size, Native.MEM_COMMIT | Native.MEM_RESERVE, Native.PAGE_EXECUTE_READWRITE);
                    if (got != 0) return got;
                }
            }
            if (regionEnd <= addr) break;
            addr = regionEnd;
        }
        return 0;
    }

    public void Free(ulong address)
    {
        if (address != 0) Native.VirtualFreeEx(_handle, address, 0, Native.MEM_RELEASE);
    }

    public void Dispose()
    {
        if (_handle != 0) { Native.CloseHandle(_handle); _handle = 0; }
        _process.Dispose();
    }

    private static unsafe class Native
    {
        public const uint PROCESS_VM_OPERATION = 0x0008, PROCESS_VM_READ = 0x0010, PROCESS_VM_WRITE = 0x0020,
            PROCESS_QUERY_INFORMATION = 0x0400, SYNCHRONIZE = 0x0010_0000;
        public const uint MEM_COMMIT = 0x1000, MEM_RESERVE = 0x2000, MEM_RELEASE = 0x8000, MEM_FREE = 0x10000;
        public const uint PAGE_EXECUTE_READWRITE = 0x40;

        [StructLayout(LayoutKind.Sequential)]
        public struct MEMORY_BASIC_INFORMATION
        {
            public ulong BaseAddress, AllocationBase;
            public uint AllocationProtect; public ushort PartitionId; private ushort _pad;
            public ulong RegionSize;
            public uint State, Protect, Type; private uint _pad2;
        }

        [DllImport("kernel32", SetLastError = true)] public static extern nint OpenProcess(uint access, bool inherit, int pid);
        [DllImport("kernel32")] public static extern bool CloseHandle(nint h);
        [DllImport("kernel32")] public static extern uint WaitForSingleObject(nint h, uint milliseconds);
        [DllImport("kernel32", SetLastError = true)] public static extern bool ReadProcessMemory(nint h, ulong addr, byte* buf, nuint size, out nuint read);
        [DllImport("kernel32", SetLastError = true)] public static extern bool WriteProcessMemory(nint h, ulong addr, byte* buf, nuint size, out nuint written);
        [DllImport("kernel32", SetLastError = true)] public static extern bool VirtualProtectEx(nint h, ulong addr, nuint size, uint protect, out uint old);
        [DllImport("kernel32", SetLastError = true)] public static extern ulong VirtualAllocEx(nint h, ulong addr, nuint size, uint type, uint protect);
        [DllImport("kernel32", SetLastError = true)] public static extern bool VirtualFreeEx(nint h, ulong addr, nuint size, uint type);
        [DllImport("kernel32", SetLastError = true)] public static extern nuint VirtualQueryEx(nint h, ulong addr, out MEMORY_BASIC_INFORMATION mbi, nuint len);
        [DllImport("kernel32")] public static extern bool FlushInstructionCache(nint h, ulong addr, nuint size);
    }
}
