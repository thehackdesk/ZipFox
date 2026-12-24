import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.RandomAccessFile;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.Deque;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.Map;
import java.util.zip.CRC32;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Lists the entries of a ZIP or JAR archive with sizes and CRC values,
 * verifies each entry's data against its stored CRC, and warns about
 * entries that would be unsafe to extract: absolute or drive-relative
 * names ("C:name" counts, not just "C:/name"), ".." escapes, and Unix
 * symbolic links or other special files. Read-only: nothing is
 * extracted.
 *
 * Usage: java ZipFoxInspect <archive.zip|archive.jar> [...]
 *
 * Exit status is deterministic regardless of argument order:
 * 2 when any archive contains an unsafe entry, otherwise 1 when any
 * archive is corrupt or unreadable, otherwise 0. A usage error
 * (no arguments) exits 64, distinct from both.
 */
public final class ZipFoxInspect {

    private ZipFoxInspect() {
    }

    static boolean isUnsafeName(String name) {
        String normalized = name.replace('\\', '/');
        // Absolute paths, and any drive prefix: "C:/x" is absolute and
        // "C:x" is drive-relative; both escape the target folder.
        if (normalized.startsWith("/") || normalized.matches("^[A-Za-z]:.*")) {
            return true;
        }
        for (String part : normalized.split("/")) {
            if (part.equals("..")) {
                return true;
            }
        }
        return false;
    }

    /**
     * Unix file-type bits from a central-directory external-attributes
     * value, or -1 when the entry was not created on Unix (the high
     * 16 bits then hold something else) or carries no mode.
     * java.util.zip.ZipEntry does not expose external attributes, so
     * the central directory is parsed directly; see below.
     */
    static int unixFileType(long externalAttributes, int versionMadeBy) {
        int host = versionMadeBy >>> 8;
        if (host != 3) {  // 3 = Unix
            return -1;
        }
        int mode = (int) ((externalAttributes >>> 16) & 0xFFFF);
        if (mode == 0) {
            return -1;
        }
        return mode & 0xF000;  // file-type bits (0170000 octal)
    }

    private static int u16(byte[] b, int off) {
        return (b[off] & 0xFF) | ((b[off + 1] & 0xFF) << 8);
    }

    private static long u32(byte[] b, int off) {
        return (b[off] & 0xFFL) | ((b[off + 1] & 0xFFL) << 8)
                | ((b[off + 2] & 0xFFL) << 16) | ((b[off + 3] & 0xFFL) << 24);
    }

    private static long u64(byte[] b, int off) {
        return u32(b, off) | (u32(b, off + 4) << 32);
    }

    /**
     * Map entry name to a queue of Unix file types (one per entry with
     * that name, in central-directory order), parsed from the central
     * directory. Handles ZIP64 end records and archives with prepended
     * bytes (self-extracting stubs). Returns an empty map when the
     * directory cannot be parsed; the caller then simply cannot flag
     * symlink entries for that archive.
     */
    static Map<String, Deque<Integer>> centralDirectoryFileTypes(File archive) {
        Map<String, Deque<Integer>> types = new HashMap<>();
        try (RandomAccessFile raf = new RandomAccessFile(archive, "r")) {
            long length = raf.length();
            int tailSize = (int) Math.min(length, 22 + 65535);
            byte[] tail = new byte[tailSize];
            raf.seek(length - tailSize);
            raf.readFully(tail);
            int eocd = -1;
            for (int i = tailSize - 22; i >= 0; i--) {
                if (u32(tail, i) == 0x06054b50L
                        && i + 22 + u16(tail, i + 20) == tailSize) {
                    eocd = i;
                    break;
                }
            }
            if (eocd < 0) {
                return types;
            }
            long eocdPos = length - tailSize + eocd;
            long count = u16(tail, eocd + 10);
            long cdSize = u32(tail, eocd + 12);
            long cdOffset = u32(tail, eocd + 16);
            long cdEnd = eocdPos;
            if (count == 0xFFFF || cdSize == 0xFFFFFFFFL
                    || cdOffset == 0xFFFFFFFFL) {
                // ZIP64: locator (20 bytes) sits before the end record,
                // pointing at the ZIP64 end record.
                if (eocdPos < 20) {
                    return types;
                }
                byte[] locator = new byte[20];
                raf.seek(eocdPos - 20);
                raf.readFully(locator);
                if (u32(locator, 0) != 0x07064b50L) {
                    return types;
                }
                long zip64Pos = u64(locator, 8);
                byte[] record = new byte[56];
                raf.seek(zip64Pos);
                raf.readFully(record);
                if (u32(record, 0) != 0x06064b50L) {
                    return types;
                }
                count = u64(record, 32);
                cdSize = u64(record, 40);
                cdOffset = u64(record, 48);
                cdEnd = zip64Pos;
            }
            // Prepended stub bytes shift every recorded offset equally.
            long shift = cdEnd - cdSize - cdOffset;
            if (shift < 0) {
                return types;
            }
            raf.seek(cdOffset + shift);
            byte[] header = new byte[46];
            for (long i = 0; i < count; i++) {
                raf.readFully(header);
                if (u32(header, 0) != 0x02014b50L) {
                    return new HashMap<>();
                }
                int versionMadeBy = u16(header, 4);
                int flags = u16(header, 8);
                int nameLen = u16(header, 28);
                int extraLen = u16(header, 30);
                int commentLen = u16(header, 32);
                long externalAttributes = u32(header, 38);
                byte[] nameBytes = new byte[nameLen];
                raf.readFully(nameBytes);
                raf.skipBytes(extraLen + commentLen);
                Charset charset = (flags & 0x800) != 0
                        ? StandardCharsets.UTF_8
                        : Charset.forName("IBM437");
                String name = new String(nameBytes, charset);
                types.computeIfAbsent(name, k -> new ArrayDeque<>())
                        .add(unixFileType(externalAttributes, versionMadeBy));
            }
        } catch (IOException | RuntimeException e) {
            return new HashMap<>();
        }
        return types;
    }

    static int inspect(File archive) {
        int unsafe = 0;
        boolean corrupt = false;
        long totalSize = 0;
        long totalCompressed = 0;
        int count = 0;
        Map<String, Deque<Integer>> fileTypes =
                centralDirectoryFileTypes(archive);
        try (ZipFile zip = new ZipFile(archive)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            while (entries.hasMoreElements()) {
                ZipEntry entry = entries.nextElement();
                count++;
                long size = Math.max(entry.getSize(), 0);
                long compressed = Math.max(entry.getCompressedSize(), 0);
                totalSize += size;
                totalCompressed += compressed;

                StringBuilder warning = new StringBuilder();
                if (isUnsafeName(entry.getName())) {
                    warning.append("  UNSAFE NAME");
                    unsafe++;
                }
                Deque<Integer> queue = fileTypes.get(entry.getName());
                int fileType = (queue == null || queue.isEmpty())
                        ? -1 : queue.poll();
                if (fileType == 0xA000) {  // 0120000 octal: symlink
                    warning.append("  UNSAFE SYMLINK");
                    unsafe++;
                } else if (fileType != -1 && fileType != 0
                        && fileType != 0x8000 && fileType != 0x4000) {
                    warning.append("  UNSAFE SPECIAL FILE");
                    unsafe++;
                }
                System.out.printf("%10d %10d  %08x  %s%s%n",
                        size, compressed, entry.getCrc(), entry.getName(),
                        warning);

                // Verify the entry data itself: decompress it fully
                // and compare CRC and length with the stored values,
                // so corrupt deflate data is caught, not just listed.
                if (!entry.isDirectory()) {
                    try (InputStream in = zip.getInputStream(entry)) {
                        if (in == null) {
                            throw new IOException("entry cannot be opened");
                        }
                        CRC32 crc = new CRC32();
                        long read = 0;
                        byte[] buffer = new byte[64 * 1024];
                        int n;
                        while ((n = in.read(buffer)) >= 0) {
                            crc.update(buffer, 0, n);
                            read += n;
                        }
                        if (entry.getCrc() != -1
                                && crc.getValue() != entry.getCrc()) {
                            throw new IOException("CRC mismatch");
                        }
                        if (entry.getSize() != -1 && read != entry.getSize()) {
                            throw new IOException("size mismatch");
                        }
                    } catch (IOException e) {
                        System.err.println("error: " + archive + ": entry "
                                + entry.getName() + " is corrupt: "
                                + e.getMessage());
                        corrupt = true;
                    }
                }
            }
        } catch (IOException e) {
            System.err.println("error: " + archive + ": " + e.getMessage());
            return unsafe > 0 ? 2 : 1;
        }
        System.out.printf("%s: %d entries, %d bytes unpacked, %d bytes packed%n",
                archive.getName(), count, totalSize, totalCompressed);
        if (unsafe > 0) {
            System.out.println("warning: " + unsafe
                    + " unsafe entry name(s); do not extract this archive as-is");
            return 2;
        }
        return corrupt ? 1 : 0;
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            System.err.println(
                    "Usage: java ZipFoxInspect <archive.zip|archive.jar> [...]");
            System.exit(64);
        }
        int exit = 0;
        for (String arg : args) {
            int code;
            if (arg.isEmpty()) {
                System.err.println("error: empty archive path");
                code = 1;
            } else {
                try {
                    code = inspect(new File(arg));
                } catch (RuntimeException e) {
                    System.err.println("error: " + arg + ": " + e.getMessage());
                    code = 1;
                }
            }
            // Unsafe (2) beats corrupt (1) whatever the argument order.
            exit = Math.max(exit, code);
        }
        System.exit(exit);
    }
}
