using System.IO.Compression;
using System.Security.Cryptography;

// zipfox-list: lists ZIP entries with sizes, verifies each entry's
// data against its stored CRC, and warns about entries that would be
// unsafe to extract: absolute or drive-relative names ("C:name"
// counts, not just "C:/name"), ".." escapes, and Unix symbolic links
// or other special files. Read-only; nothing is extracted. Useful on
// Windows where .NET is already present.
//
// Usage: zipfox-list <archive.zip> [...]
//
// Exit status is deterministic regardless of argument order:
// 2 when any archive contains an unsafe entry, otherwise 1 when any
// archive is corrupt or unreadable, otherwise 0. A usage error
// (no arguments) exits 64, distinct from both.

static bool IsUnsafeName(string name)
{
    string normalized = name.Replace('\\', '/');
    // Absolute paths, and any drive prefix: "C:/x" is absolute and
    // "C:x" is drive-relative; both escape the target folder.
    if (normalized.StartsWith('/') ||
        (normalized.Length >= 2 && char.IsLetter(normalized[0]) &&
         normalized[1] == ':'))
    {
        return true;
    }
    return normalized.Split('/').Contains("..");
}

// Unix file-type bits live in the high 16 bits of the external
// attributes when the archive was created on Unix; archives created
// on Windows carry DOS attributes in the low byte and leave the high
// bits zero, so a zero mode simply means "unknown, assume regular".
static string UnsafeTypeWarning(ZipArchiveEntry entry)
{
    int mode = (entry.ExternalAttributes >> 16) & 0xFFFF;
    int fileType = mode & 0xF000;
    if (fileType == 0xA000) // 0120000 octal: symbolic link
    {
        return "  UNSAFE SYMLINK";
    }
    if (mode != 0 && fileType != 0 && fileType != 0x8000 && fileType != 0x4000)
    {
        return "  UNSAFE SPECIAL FILE";
    }
    return "";
}

// CRC-32 (IEEE) table, built once. System.IO.Hashing.Crc32 ships as a
// separate package, so the checksum is computed here to keep this
// tool dependency-free.
static uint[] BuildCrcTable()
{
    var table = new uint[256];
    for (uint i = 0; i < table.Length; i++)
    {
        uint crc = i;
        for (int bit = 0; bit < 8; bit++)
        {
            crc = (crc & 1) != 0 ? 0xEDB88320u ^ (crc >> 1) : crc >> 1;
        }
        table[i] = crc;
    }
    return table;
}

static uint Crc32Update(uint[] table, uint crc, ReadOnlySpan<byte> data)
{
    foreach (byte b in data)
    {
        crc = table[(crc ^ b) & 0xFF] ^ (crc >> 8);
    }
    return crc;
}

// Decompress one entry fully and check its CRC and length, so
// corrupt deflate data is caught, not just listed. Returns an error
// message, or null when the entry is sound.
static string? VerifyEntry(ZipArchiveEntry entry, uint[] crcTable)
{
    try
    {
        using Stream stream = entry.Open();
        uint crc = 0xFFFFFFFFu;
        long read = 0;
        byte[] buffer = new byte[64 * 1024];
        int n;
        while ((n = stream.Read(buffer, 0, buffer.Length)) > 0)
        {
            crc = Crc32Update(crcTable, crc, buffer.AsSpan(0, n));
            read += n;
        }
        crc ^= 0xFFFFFFFFu;
        if (crc != entry.Crc32)
        {
            return "CRC mismatch";
        }
        if (read != entry.Length)
        {
            return "size mismatch";
        }
        return null;
    }
    catch (Exception ex) when (ex is IOException or InvalidDataException
                               or NotSupportedException)
    {
        return ex.Message;
    }
}

static string Sha256Of(string path)
{
    using FileStream stream = File.OpenRead(path);
    return Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
}

if (args.Length == 0)
{
    Console.Error.WriteLine("Usage: zipfox-list <archive.zip> [...]");
    return 64;
}

int exit = 0;
uint[] crcTable = BuildCrcTable();
foreach (string path in args)
{
    if (string.IsNullOrEmpty(path))
    {
        Console.Error.WriteLine("error: empty archive path");
        exit = Math.Max(exit, 1);
        continue;
    }
    try
    {
        using ZipArchive archive = ZipFile.OpenRead(path);
        long totalSize = 0;
        long totalCompressed = 0;
        int unsafeCount = 0;
        bool corrupt = false;
        foreach (ZipArchiveEntry entry in archive.Entries)
        {
            totalSize += entry.Length;
            totalCompressed += entry.CompressedLength;
            string warning = "";
            if (IsUnsafeName(entry.FullName))
            {
                warning += "  UNSAFE NAME";
                unsafeCount++;
            }
            string typeWarning = UnsafeTypeWarning(entry);
            if (typeWarning.Length > 0)
            {
                warning += typeWarning;
                unsafeCount++;
            }
            Console.WriteLine(
                $"{entry.Length,10} {entry.CompressedLength,10}  {entry.FullName}{warning}");

            bool isDirectory = entry.FullName.EndsWith('/') ||
                               entry.FullName.EndsWith('\\');
            if (!isDirectory)
            {
                string? error = VerifyEntry(entry, crcTable);
                if (error is not null)
                {
                    Console.Error.WriteLine(
                        $"error: {path}: entry {entry.FullName} is corrupt: {error}");
                    corrupt = true;
                }
            }
        }
        Console.WriteLine(
            $"{Path.GetFileName(path)}: {archive.Entries.Count} entries, " +
            $"{totalSize} bytes unpacked, {totalCompressed} bytes packed");
        Console.WriteLine($"sha256: {Sha256Of(path)}");
        if (unsafeCount > 0)
        {
            Console.WriteLine(
                $"warning: {unsafeCount} unsafe entry name(s); " +
                "do not extract this archive as-is");
            exit = Math.Max(exit, 2);
        }
        else if (corrupt)
        {
            exit = Math.Max(exit, 1);
        }
    }
    catch (Exception ex) when (ex is IOException or InvalidDataException
                               or UnauthorizedAccessException
                               or ArgumentException or NotSupportedException)
    {
        Console.Error.WriteLine($"error: {path}: {ex.Message}");
        // Unsafe (2) beats corrupt (1) whatever the argument order.
        exit = Math.Max(exit, 1);
    }
}
return exit;
