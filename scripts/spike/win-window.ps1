# S8 (Stamp): give the visible windows of the running spike profile their own AppUserModelID.
# S7 (Quit): ask that process to quit through the Restart Manager, by PID and start time only, never forcing.
param(
    [Parameter(Mandatory)][ValidateSet('ClaudeData', 'Roaming')][string]$Root,
    [Parameter(Mandatory)][ValidateSet('Stamp', 'Quit')][string]$Action
)
. (Join-Path $PSScriptRoot 'win-common.ps1')
Assert-OutsidePackage
$targets = @(Get-SpikeProcess (Get-SpikeDir $Root))
if ($targets.Count -ne 1) { throw "Expected one running spike process, found $($targets.Count)." }
$target = Get-Process -Id $targets[0].ProcessId

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace DoppelSpike {
  [StructLayout(LayoutKind.Sequential, Pack = 4)] public struct PropertyKey { public Guid Id; public uint Pid; }
  [StructLayout(LayoutKind.Sequential)] public struct PropVariant {
    public ushort Type, R1, R2, R3; public IntPtr Value, Value2; }
  [ComImport, Guid("886D8EEB-8CF2-4446-8D02-CDBA1DBDCF99"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
  public interface IPropertyStore {
    void GetCount(out uint count);
    void GetAt(uint index, out PropertyKey key);
    void GetValue(ref PropertyKey key, out PropVariant value);
    void SetValue(ref PropertyKey key, ref PropVariant value);
    void Commit();
  }
  [StructLayout(LayoutKind.Sequential)] public struct UniqueProcess {
    public int Id; public System.Runtime.InteropServices.ComTypes.FILETIME Start; }
  public static class Win {
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc proc, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("shell32.dll", PreserveSig = false)]
    static extern void SHGetPropertyStoreForWindow(IntPtr hwnd, ref Guid iid, out IPropertyStore store);
    [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
    static extern int RmStartSession(out uint session, int flags, System.Text.StringBuilder key);
    [DllImport("rstrtmgr.dll")] static extern int RmEndSession(uint session);
    [DllImport("rstrtmgr.dll")] static extern int RmShutdown(uint session, uint flags, IntPtr status);
    [DllImport("rstrtmgr.dll", CharSet = CharSet.Unicode)]
    static extern int RmRegisterResources(uint session, uint files, string[] fileNames, uint apps,
      [In] UniqueProcess[] processes, uint services, string[] serviceNames);

    public static int Stamp(int pid, string appId) {
      int done = 0;
      EnumWindows(delegate(IntPtr hwnd, IntPtr param) {
        int owner;
        GetWindowThreadProcessId(hwnd, out owner);
        if (owner != pid || !IsWindowVisible(hwnd)) return true;
        Guid iid = typeof(IPropertyStore).GUID;
        IPropertyStore store;
        SHGetPropertyStoreForWindow(hwnd, ref iid, out store);
        // PKEY_AppUserModel_ID
        PropertyKey key = new PropertyKey();
        key.Id = new Guid("9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3");
        key.Pid = 5;
        PropVariant value = new PropVariant();
        value.Type = 31; // VT_LPWSTR
        value.Value = Marshal.StringToCoTaskMemUni(appId);
        try { store.SetValue(ref key, ref value); store.Commit(); done++; }
        finally { Marshal.FreeCoTaskMem(value.Value); Marshal.ReleaseComObject(store); }
        return true;
      }, IntPtr.Zero);
      return done;
    }

    public static int Quit(int pid, long start) {
      uint session;
      int code = RmStartSession(out session, 0, new System.Text.StringBuilder(33));
      if (code != 0) return code;
      try {
        UniqueProcess process = new UniqueProcess();
        process.Id = pid;
        process.Start.dwLowDateTime = unchecked((int)(start & 0xFFFFFFFF));
        process.Start.dwHighDateTime = (int)(start >> 32);
        code = RmRegisterResources(session, 0, null, 1, new UniqueProcess[] { process }, 0, null);
        return code != 0 ? code : RmShutdown(session, 0, IntPtr.Zero);
      } finally { RmEndSession(session); }
    }
  }
}
'@

Confirm-Spike "$Action process $($target.Id) of the spike profile"
if ($Action -eq 'Stamp') {
    "windows stamped: $([DoppelSpike.Win]::Stamp($target.Id, 'Doppel.Instance.spike'))"
} else {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $code = [DoppelSpike.Win]::Quit($target.Id, $target.StartTime.ToFileTimeUtc())
    $exited = $target.WaitForExit(15000)
    "RmShutdown=$code exited=$exited after $([int]$watch.Elapsed.TotalSeconds) s"
}
