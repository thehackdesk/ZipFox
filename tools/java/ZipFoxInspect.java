import java.io.File;
import java.io.IOException;
import java.util.Enumeration;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Lists the entries of a ZIP or JAR archive with sizes and CRC values,
 * and warns about entry names that would be unsafe to extract
 * (absolute paths or ".." escapes). Read-only: nothing is extracted.
 *
 * Usage: java ZipFoxInspect <archive.zip|archive.jar> [...]
 */
public final class ZipFoxInspect {

    private ZipFoxInspect() {
    }

    static boolean isUnsafeName(String name) {
        String normalized = name.replace('\\', '/');
        if (normalized.startsWith("/") || normalized.matches("^[A-Za-z]:/.*")) {
            return true;
        }
        for (String part : normalized.split("/")) {
            if (part.equals("..")) {
                return true;
            }
        }
        return false;
    }

    static int inspect(File archive) {
        int unsafe = 0;
        long totalSize = 0;
        long totalCompressed = 0;
        int count = 0;
        try (ZipFile zip = new ZipFile(archive)) {
            Enumeration<? extends ZipEntry> entries = zip.entries();
            while (entries.hasMoreElements()) {
                ZipEntry entry = entries.nextElement();
                count++;
                long size = Math.max(entry.getSize(), 0);
                long compressed = Math.max(entry.getCompressedSize(), 0);
                totalSize += size;
                totalCompressed += compressed;
                String warning = "";
                if (isUnsafeName(entry.getName())) {
                    warning = "  UNSAFE NAME";
                    unsafe++;
                }
                System.out.printf("%10d %10d  %08x  %s%s%n",
                        size, compressed, entry.getCrc(), entry.getName(), warning);
            }
        } catch (IOException e) {
            System.err.println("error: " + archive + ": " + e.getMessage());
            return 1;
        }
        System.out.printf("%s: %d entries, %d bytes unpacked, %d bytes packed%n",
                archive.getName(), count, totalSize, totalCompressed);
        if (unsafe > 0) {
            System.out.println("warning: " + unsafe
                    + " unsafe entry name(s); do not extract this archive as-is");
            return 2;
        }
        return 0;
    }

    public static void main(String[] args) {
        if (args.length == 0) {
            System.err.println("Usage: java ZipFoxInspect <archive.zip|archive.jar> [...]");
            System.exit(2);
        }
        int exit = 0;
        for (String arg : args) {
            int code = inspect(new File(arg));
            if (code != 0) {
                exit = code;
            }
        }
        System.exit(exit);
    }
}
