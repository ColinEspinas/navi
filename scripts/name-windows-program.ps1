# Gives a Windows program the name and the version Windows shows for it: in
# the Task Manager, the firewall's questions, the file's properties. It
# replaces the program's version information, whatever it had; and, given an
# icon, its icons, the first of which the Explorer, the taskbar and the
# browser's windows show.
#
#   scripts/name-windows-program.ps1 -Program dist/Navi/navi.exe -Name Navi -Version 0.1.0 -Icon crates/app/assets/icon/navi.ico
param(
    [Parameter(Mandatory)] [string]$Program,
    [Parameter(Mandatory)] [string]$Name,
    # Up to four numbers: 0.1.0, or 1.2.3.4.
    [Parameter(Mandatory)] [string]$Version,
    # An .ico file.
    [string]$Icon
)

$ErrorActionPreference = "Stop"

Add-Type -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;

public static class ProgramVersion {
    const ushort English = 0x0409;
    const ushort Unicode = 0x04B0;
    static readonly IntPtr Version = (IntPtr)16;
    static readonly IntPtr First = (IntPtr)1;

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryEx(string file, IntPtr reserved, uint flags);
    [DllImport("kernel32.dll")]
    static extern bool FreeLibrary(IntPtr module);
    delegate bool LanguageFound(IntPtr module, IntPtr type, IntPtr name, ushort language, IntPtr param);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EnumResourceLanguages(IntPtr module, IntPtr type, IntPtr name, LanguageFound found, IntPtr param);
    delegate bool NameFound(IntPtr module, IntPtr type, IntPtr name, IntPtr param);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EnumResourceNames(IntPtr module, IntPtr type, NameFound found, IntPtr param);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, string name, ushort language, byte[] data, uint size);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, uint size);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool EndUpdateResource(IntPtr update, bool discard);

    public static void Write(string program, string name, string version) {
        ushort[] parts = Parts(version);
        uint high = ((uint)parts[0] << 16) | parts[1];
        uint low = ((uint)parts[2] << 16) | parts[3];
        var strings = new List<byte[]> {
            Text("CompanyName", name),
            Text("FileDescription", name),
            Text("FileVersion", version),
            Text("InternalName", Path.GetFileNameWithoutExtension(program)),
            Text("OriginalFilename", Path.GetFileName(program)),
            Text("ProductName", name),
            Text("ProductVersion", version),
        };
        byte[] info = Block("VS_VERSION_INFO", Fixed(high, low), 52, 0, new List<byte[]> {
            Block("StringFileInfo", null, 0, 1, new List<byte[]> {
                Block(English.ToString("X4") + Unicode.ToString("X4"), null, 0, 1, strings),
            }),
            Block("VarFileInfo", null, 0, 1, new List<byte[]> {
                Block("Translation", BitConverter.GetBytes((uint)(Unicode << 16 | English)), 4, 0, new List<byte[]>()),
            }),
        });

        List<ushort> languages = Languages(program);
        IntPtr update = BeginUpdateResource(program, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool written = false;
        try {
            foreach (ushort language in languages) {
                if (!UpdateResource(update, Version, First, language, null, 0)) throw new Win32Exception();
            }
            if (!UpdateResource(update, Version, First, English, info, (uint)info.Length)) throw new Win32Exception();
            written = true;
        } finally {
            if (!EndUpdateResource(update, !written) && written) throw new Win32Exception();
        }
    }

    static readonly IntPtr IconPicture = (IntPtr)3;
    static readonly IntPtr IconGroup = (IntPtr)14;

    // Replaces the program's icons with those of the .ico file: its pictures,
    // then their group, the program's first, as number 1.
    public static void WriteIcon(string program, string icon) {
        byte[] file = File.ReadAllBytes(icon);
        if (BitConverter.ToUInt16(file, 0) != 0 || BitConverter.ToUInt16(file, 2) != 1) throw new InvalidDataException("not an icon: " + icon);
        int count = BitConverter.ToUInt16(file, 4);

        // The icons the program has, to be removed: by number, or by name.
        var had = new List<Tuple<IntPtr, object, ushort>>();
        IntPtr module = LoadLibraryEx(program, IntPtr.Zero, 0x2 | 0x20);
        if (module == IntPtr.Zero) throw new Win32Exception();
        try {
            foreach (IntPtr type in new[] { IconPicture, IconGroup }) {
                EnumResourceNames(module, type, (m, t, name, p) => {
                    object kept = ((ulong)name >> 16) == 0 ? (object)(int)name : Marshal.PtrToStringUni(name);
                    EnumResourceLanguages(m, t, name, (m2, t2, n2, language, p2) => { had.Add(Tuple.Create(type, kept, language)); return true; }, IntPtr.Zero);
                    return true;
                }, IntPtr.Zero);
            }
        } finally {
            FreeLibrary(module);
        }

        var group = new MemoryStream();
        var writer = new BinaryWriter(group);
        writer.Write((ushort)0);
        writer.Write((ushort)1);
        writer.Write((ushort)count);
        var pictures = new List<byte[]>();
        for (int i = 0; i < count; i++) {
            int entry = 6 + 16 * i;
            int length = BitConverter.ToInt32(file, entry + 8);
            int offset = BitConverter.ToInt32(file, entry + 12);
            var picture = new byte[length];
            Array.Copy(file, offset, picture, 0, length);
            pictures.Add(picture);
            // The file's entry, its offset replaced by the picture's number.
            writer.Write(file, entry, 12);
            writer.Write((ushort)(i + 1));
        }
        byte[] directory = group.ToArray();

        IntPtr update = BeginUpdateResource(program, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool written = false;
        try {
            foreach (var old in had) {
                bool removed = old.Item2 is int
                    ? UpdateResource(update, old.Item1, (IntPtr)(int)old.Item2, old.Item3, null, 0)
                    : UpdateResource(update, old.Item1, (string)old.Item2, old.Item3, null, 0);
                if (!removed) throw new Win32Exception();
            }
            for (int i = 0; i < pictures.Count; i++) {
                if (!UpdateResource(update, IconPicture, (IntPtr)(i + 1), English, pictures[i], (uint)pictures[i].Length)) throw new Win32Exception();
            }
            if (!UpdateResource(update, IconGroup, First, English, directory, (uint)directory.Length)) throw new Win32Exception();
            written = true;
        } finally {
            if (!EndUpdateResource(update, !written) && written) throw new Win32Exception();
        }
    }

    static ushort[] Parts(string version) {
        string[] given = version.Split('.');
        if (given.Length > 4) throw new ArgumentException("more than four numbers: " + version);
        var parts = new ushort[4];
        for (int i = 0; i < given.Length; i++) parts[i] = ushort.Parse(given[i]);
        return parts;
    }

    // The languages the program has version information in, to be replaced.
    static List<ushort> Languages(string program) {
        var found = new List<ushort>();
        // As data, and as an image to read resources from: nothing of it runs.
        IntPtr module = LoadLibraryEx(program, IntPtr.Zero, 0x2 | 0x20);
        if (module == IntPtr.Zero) throw new Win32Exception();
        try {
            EnumResourceLanguages(module, Version, First, (m, t, n, language, p) => { found.Add(language); return true; }, IntPtr.Zero);
        } finally {
            FreeLibrary(module);
        }
        return found;
    }

    static byte[] Fixed(uint high, uint low) {
        var stream = new MemoryStream();
        var writer = new BinaryWriter(stream);
        foreach (uint value in new uint[] {
            0xFEEF04BD, 0x00010000, high, low, high, low,
            0x3F, 0, 0x00040004, 1, 0, 0, 0,
        }) writer.Write(value);
        return stream.ToArray();
    }

    static byte[] Text(string key, string value) {
        return Block(key, Encoding.Unicode.GetBytes(value + "\0"), (ushort)(value.Length + 1), 1, new List<byte[]>());
    }

    // One block of version information: its length, its value's, its kind,
    // its key, its value, then its children, each on a four-byte boundary.
    static byte[] Block(string key, byte[] value, ushort valueLength, ushort kind, List<byte[]> children) {
        var stream = new MemoryStream();
        var writer = new BinaryWriter(stream);
        writer.Write((ushort)0);
        writer.Write(valueLength);
        writer.Write(kind);
        writer.Write(Encoding.Unicode.GetBytes(key + "\0"));
        if (value != null) {
            Align(writer);
            writer.Write(value);
        }
        foreach (byte[] child in children) {
            Align(writer);
            writer.Write(child);
        }
        byte[] block = stream.ToArray();
        BitConverter.GetBytes((ushort)block.Length).CopyTo(block, 0);
        return block;
    }

    static void Align(BinaryWriter writer) {
        while (writer.BaseStream.Position % 4 != 0) writer.Write((byte)0);
    }
}
"@

[ProgramVersion]::Write((Resolve-Path $Program).Path, $Name, $Version)
"named {0}: {1} {2}" -f $Program, $Name, $Version
if ($Icon) {
    [ProgramVersion]::WriteIcon((Resolve-Path $Program).Path, (Resolve-Path $Icon).Path)
    "gave {0} the icon {1}" -f $Program, $Icon
}
