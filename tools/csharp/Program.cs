using System.IO.Compression;
using System.Security.Cryptography;

// zipfox-list: lists ZIP entries with sizes and warns about entry
// names that would be unsafe to extract. Read-only; nothing is
// extracted. Useful on Windows where .NET is already present.
//
// Usage: zipfox-list <archive.zip> [...]

static bool IsUnsafeName(string name)
{
    string normalized = name.Replace('\\', '/');
    if (normalized.StartsWith('/') ||
        (normalized.Length >= 3 && char.IsLetter(normalized[0]) &&
         normalized[1] == ':' && normalized[2] == '/'))
    {
        return true;
    }
    return normalized.Split('/').Contains("..");
}

static string Sha256Of(string path)
{
    using FileStream stream = File.OpenRead(path);
    return Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
}

if (args.Length == 0)
{
    Console.Error.WriteLine("Usage: zipfox-list <archive.zip> [...]");
    return 2;
}

int exit = 0;
foreach (string path in args)
{
    try
    {
        using ZipArchive archive = ZipFile.OpenRead(path);
        long totalSize = 0;
        long totalCompressed = 0;
        int unsafeCount = 0;
        foreach (ZipArchiveEntry entry in archive.Entries)
        {
            totalSize += entry.Length;
            totalCompressed += entry.CompressedLength;
            string warning = "";
            if (IsUnsafeName(entry.FullName))
            {
                warning = "  UNSAFE NAME";
                unsafeCount++;
            }
            Console.WriteLine(
                $"{entry.Length,10} {entry.CompressedLength,10}  {entry.FullName}{warning}");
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
            exit = 2;
        }
    }
    catch (Exception ex) when (ex is IOException or InvalidDataException
                               or UnauthorizedAccessException)
    {
        Console.Error.WriteLine($"error: {path}: {ex.Message}");
        exit = 1;
    }
}
return exit;
