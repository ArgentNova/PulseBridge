# Stamp the Windows release copy only. The Cargo output remains untouched.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Icon)
$ErrorActionPreference = 'Stop'
if (-not ('PulseBridgeIcon' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.ComponentModel;
using System.Runtime.InteropServices;

public static class PulseBridgeIcon {
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr BeginUpdateResource(string file, bool clear);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool UpdateResource(IntPtr h, IntPtr type, IntPtr id, ushort lang, byte[] data, int size);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool EndUpdateResource(IntPtr h, bool discard);

    static void Write(IntPtr h, int type, int id, byte[] bytes) {
        if (!UpdateResource(h, (IntPtr)type, (IntPtr)id, 0, bytes, bytes.Length))
            throw new Win32Exception();
    }

    public static void Embed(string exe, byte[] ico) {
        int count = BitConverter.ToUInt16(ico, 4);
        if (BitConverter.ToUInt32(ico, 0) != 65536 || count == 0 || 6 + count*16 > ico.Length)
            throw new InvalidDataException("Bad ICO directory");
        var h = BeginUpdateResource(exe, false);
        if (h == IntPtr.Zero) throw new Win32Exception();
        try {
            // RT_GROUP_ICON replaces each ICO file offset with a WORD resource ID.
            var group = new byte[6 + 14*count];
            Array.Copy(ico, group, 6);
            for (int i=0; i<count; ++i) {
                int src = 6 + 16*i, dst = 6 + 14*i;
                Array.Copy(ico, src, group, dst, 12);
                Array.Copy(BitConverter.GetBytes((ushort)(i+1)), 0, group, dst+12, 2);
                int offset = BitConverter.ToInt32(ico, src+12), size = BitConverter.ToInt32(ico, src+8);
                if (size <= 0 || offset < 0 || offset > ico.Length-size) throw new InvalidDataException();
                var data = new byte[size];
                Array.Copy(ico, offset, data, 0, size);
                Write(h, 3, i+1, data);
            }
            Write(h, 14, 1, group);
        } catch {
            EndUpdateResource(h, true);
            throw;
        }
        if (!EndUpdateResource(h, false)) throw new Win32Exception();
    }
}
'@
}
[PulseBridgeIcon]::Embed((Resolve-Path $Exe).Path, [IO.File]::ReadAllBytes((Resolve-Path $Icon).Path))
