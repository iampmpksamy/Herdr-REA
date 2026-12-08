# HERDR REA M08 S17: detached survival under a kill-on-close Job object (Windows; the
# GitHub-hosted runner of ci.yml (job connector-windows), called by scripts/ci/connector-harness.mjs, phase "job").
#
# A new Job object (KILL_ON_JOB_CLOSE | BREAKAWAY_OK) gets a cmd.exe that, after about 2 s (so the
# assignment comes first), starts a control process (ping) inside the job and then runs
# `optermix-connector ensure-running`. The connector starts its daemon with
# DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB | CREATE_NO_WINDOW,
# so the daemon must not be in the job. When the daemon is online (status.json, a pid other than
# -OldPid) the job's process list is read and the job is closed: the control process must end and
# the daemon must live on. Prints one JSON line; terminals are never touched.
param(
    [Parameter(Mandatory = $true)] [string] $Connector,
    [Parameter(Mandatory = $true)] [string] $AppHome,
    [Parameter(Mandatory = $true)] [string] $Session,
    [Parameter(Mandatory = $true)] [string] $Hc,
    [int] $OldPid = 0,
    [int] $TimeoutSeconds = 60
)
$ErrorActionPreference = 'Stop'
if ($Session -notmatch '^rea-m08-[a-z0-9]+-[a-z0-9]+$') { throw "refusing core session '$Session'" }
foreach ($p in @($Connector, $Hc)) { if (-not (Test-Path -LiteralPath $p -PathType Leaf)) { throw "missing $p" } }

Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class ReaJob {
    [StructLayout(LayoutKind.Sequential)]
    public struct BasicLimits {
        public long PerProcessUserTimeLimit;
        public long PerJobUserTimeLimit;
        public uint LimitFlags;
        public UIntPtr MinimumWorkingSetSize;
        public UIntPtr MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public UIntPtr Affinity;
        public uint PriorityClass;
        public uint SchedulingClass;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct IoCounters { public ulong R, W, O, RB, WB, OB; }
    [StructLayout(LayoutKind.Sequential)]
    public struct ExtendedLimits {
        public BasicLimits Basic;
        public IoCounters Io;
        public UIntPtr ProcessMemoryLimit;
        public UIntPtr JobMemoryLimit;
        public UIntPtr PeakProcessMemoryUsed;
        public UIntPtr PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr CreateJobObjectW(IntPtr attributes, string name);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetInformationJobObject(IntPtr job, int infoClass, ref ExtendedLimits info, int length);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool QueryInformationJobObject(IntPtr job, int infoClass, IntPtr info, int length, out int returned);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool IsProcessInJob(IntPtr process, IntPtr job, out bool result);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool CloseHandle(IntPtr handle);

    const int ExtendedLimitInformation = 9;
    const int BasicProcessIdList = 3;
    const uint KILL_ON_JOB_CLOSE = 0x2000;
    const uint BREAKAWAY_OK = 0x800;

    public static IntPtr Create() {
        IntPtr job = CreateJobObjectW(IntPtr.Zero, null);
        if (job == IntPtr.Zero) throw new Win32Exception();
        ExtendedLimits info = new ExtendedLimits();
        info.Basic.LimitFlags = KILL_ON_JOB_CLOSE | BREAKAWAY_OK;
        if (!SetInformationJobObject(job, ExtendedLimitInformation, ref info, Marshal.SizeOf(typeof(ExtendedLimits)))) throw new Win32Exception();
        return job;
    }

    public static void Assign(IntPtr job, IntPtr process) {
        if (!AssignProcessToJobObject(job, process)) throw new Win32Exception();
    }

    public static bool InAnyJob(IntPtr process) {
        bool r;
        if (!IsProcessInJob(process, IntPtr.Zero, out r)) throw new Win32Exception();
        return r;
    }

    // JOBOBJECT_BASIC_PROCESS_ID_LIST: two DWORDs, then ULONG_PTR ids (offset 8 on x64).
    public static long[] Pids(IntPtr job) {
        const int max = 1024;
        int size = 8 + IntPtr.Size * max;
        IntPtr buf = Marshal.AllocHGlobal(size);
        try {
            int returned;
            if (!QueryInformationJobObject(job, BasicProcessIdList, buf, size, out returned)) throw new Win32Exception();
            int listed = Marshal.ReadInt32(buf, 4);
            long[] pids = new long[listed];
            for (int i = 0; i < listed; i++) pids[i] = Marshal.ReadIntPtr(buf, 8 + IntPtr.Size * i).ToInt64();
            return pids;
        } finally {
            Marshal.FreeHGlobal(buf);
        }
    }

    public static void Close(IntPtr job) { CloseHandle(job); }
}
'@

$job = [ReaJob]::Create()
$inner = 'ping -n 3 127.0.0.1 >NUL & start "" /B ping -n 120 127.0.0.1 >NUL & "{0}" --home "{1}" --session {2} --hc "{3}" ensure-running --json >NUL' -f $Connector, $AppHome, $Session, $Hc
$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = Join-Path $env:SystemRoot 'System32\cmd.exe'
$psi.Arguments = '/d /s /c "' + $inner + '"'
$psi.UseShellExecute = $false
$psi.CreateNoWindow = $true
$cmd = [System.Diagnostics.Process]::Start($psi)
$cmdInJobBefore = [ReaJob]::InAnyJob($cmd.Handle)
[ReaJob]::Assign($job, $cmd.Handle)

$statusFile = Join-Path $AppHome 'connector\status.json'
$deadline = (Get-Date).AddSeconds($TimeoutSeconds)
$st = $null
while ((Get-Date) -lt $deadline) {
    try { $st = Get-Content -Raw -LiteralPath $statusFile | ConvertFrom-Json } catch { $st = $null }
    if ($st -and $st.state -eq 'online' -and $st.pid -and [int64]$st.pid -ne [int64]$OldPid) { break }
    $st = $null
    Start-Sleep -Milliseconds 250
}
if (-not $st) {
    [ReaJob]::Close($job)
    throw "the daemon started inside the job did not come online within $TimeoutSeconds s"
}
$daemonPid = [int64]$st.pid
$inJob = @([ReaJob]::Pids($job))
$daemonInJob = $inJob -contains $daemonPid
$others = @($inJob | Where-Object { $_ -ne $daemonPid })
# KILL_ON_JOB_CLOSE: closing the last handle ends every process still in the job.
[ReaJob]::Close($job)
Start-Sleep -Seconds 3
$daemonAlive = $null -ne (Get-Process -Id $daemonPid -ErrorAction SilentlyContinue)
$othersAlive = @($others | Where-Object { $null -ne (Get-Process -Id ([int]$_) -ErrorAction SilentlyContinue) })
[ordered]@{
    ok                         = ($daemonAlive -and -not $daemonInJob -and $others.Count -ge 1 -and $othersAlive.Count -eq 0)
    daemon_pid                 = $daemonPid
    daemon_in_job              = $daemonInJob
    daemon_alive_after_close   = $daemonAlive
    job_pids_before_close      = $inJob
    job_pids_alive_after_close = $othersAlive
    cmd_in_a_job_before_assign = $cmdInJobBefore
} | ConvertTo-Json -Compress
